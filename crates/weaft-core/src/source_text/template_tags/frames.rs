use super::delimiters::{TagEnd, raw_closer};
use std::collections::BTreeMap;
use std::ops::Range;

#[derive(Default)]
pub(super) struct LexicalFrames {
    pub(super) quotes: Vec<(usize, Option<usize>)>,
    pub(super) tag_openers: Vec<(usize, bool)>,
    pub(super) newlines: Vec<usize>,
    pub(super) regions: Vec<FramedRegion>,
    pub(super) raw_closers: Vec<(usize, usize)>,
    pub(super) sites: Vec<FrameSite>,
}

impl LexicalFrames {
    pub(super) fn new(source: &str) -> Self {
        let bytes = source.as_bytes();
        let mut index = Self::default();
        index.sites.push(FrameSite {
            offset: bytes.len(),
            ..FrameSite::default()
        });
        let mut next_quote = [None; 2];
        let mut comment_closers = [None; 2];
        for (offset, &byte) in bytes.iter().enumerate().rev() {
            let mut parent = index.sites.len() - 1;
            let mut site = FrameSite {
                offset,
                ..FrameSite::default()
            };
            site.depth = match bytes[offset..] {
                [b'{', ..] => {
                    if index.record_opener(source, offset, comment_closers) {
                        parent = 0;
                        site.resume = Some(offset);
                        0
                    } else {
                        1
                    }
                },
                [b'#', b'}', ..] => {
                    comment_closers = [Some(offset + 2), comment_closers[0]];
                    continue;
                },
                [b'\n', ..] => {
                    index.newlines.push(offset);
                    continue;
                },
                [b'\'' | b'"', ..] => {
                    if let Some(end) = index.record_quote(bytes, offset, &mut next_quote) {
                        parent = index.sites.partition_point(|site| site.offset >= end) - 1;
                    } else {
                        parent = 0;
                        site.resume = Some(offset + 1);
                    }
                    0
                },
                [b'(' | b'[', ..] => 1,
                [b')' | b']' | b'}', ..] => -1,
                _ => 0,
            };
            let close = offset + usize::from(matches!(byte, b'-' | b'+'));
            site.closer = match bytes[close..] {
                [b'%', b'}', ..] => Some((0, TagEnd::Closed(offset, close + 2))),
                [b'}', b'}', ..] => Some((1, TagEnd::Closed(offset, close + 2))),
                _ => None,
            };
            index.record_site(parent, site);
        }
        index.quotes.reverse();
        index.tag_openers.reverse();
        index.newlines.reverse();
        index.raw_closers.reverse();
        index
    }

    fn record_site(&mut self, parent: usize, mut site: FrameSite) {
        let node = self.sites.len();
        if site.depth == 0 && site.closer.is_none() && site.resume.is_none() && parent == node - 1 {
            return;
        }
        site.depth += self.sites[parent].depth;
        site.sibling = self.sites[parent].child.replace(node);
        self.sites.push(site);
    }

    fn record_opener(
        &mut self,
        source: &str,
        offset: usize,
        comment_closers: [Option<usize>; 2],
    ) -> bool {
        match source.as_bytes().get(offset + 1) {
            Some(b'%') => {
                self.tag_openers.push((offset, false));
                if let Some(after) = raw_closer(&source[offset + 2..]) {
                    self.raw_closers.push((offset, source.len() - after.len()));
                }
                return true;
            },
            Some(b'{') => self.tag_openers.push((offset, true)),
            Some(b'#') => {
                // In `{#}`, the opener's own hash cannot close the comment.
                if let Some(end) = comment_closers
                    .into_iter()
                    .flatten()
                    .find(|&end| end >= offset + 4)
                {
                    self.regions.push(FramedRegion {
                        start: offset,
                        end,
                        kind: RegionKind::Comment,
                    });
                }
            },
            _ => {},
        }
        false
    }

    fn record_quote(
        &mut self,
        bytes: &[u8],
        offset: usize,
        next_quote: &mut [Option<usize>; 2],
    ) -> Option<usize> {
        let delimiter = usize::from(bytes[offset] == b'"');
        let end = next_quote[delimiter];
        self.quotes.push((offset, end));
        let escapes = bytes[..offset]
            .iter()
            .rev()
            .take_while(|&&ch| ch == b'\\')
            .count();
        if escapes % 2 == 0 {
            next_quote[delimiter] = Some(offset + 1);
        }
        end
    }
}

#[derive(Default)]
pub(super) struct FrameSite {
    pub(super) offset: usize,
    pub(super) depth: isize,
    pub(super) child: Option<usize>,
    pub(super) sibling: Option<usize>,
    pub(super) resume: Option<usize>,
    pub(super) closer: Option<(usize, TagEnd)>,
    pub(super) tags: [Option<TagEnd>; 2],
}

pub(super) enum Visit {
    Enter,
    Leave(Option<TagEnd>),
}

pub(super) fn resolve_tag_ends(sites: &mut [FrameSite]) {
    // Lexical advances point toward EOF or an interruption. Along that path,
    // equal remaining depth identifies the closest delimiter at the starting depth.
    let mut nearest = [BTreeMap::new(), BTreeMap::new()];
    let mut visits = vec![(0, None, Visit::Enter)];
    while let Some((node, inherited_resume, visit)) = visits.pop() {
        let site = &mut sites[node];
        match visit {
            Visit::Enter => {
                let resume = site.resume.or(inherited_resume);
                let replaced = site
                    .closer
                    .and_then(|(kind, tag)| nearest[kind].insert(site.depth, tag));
                site.tags = std::array::from_fn(|kind| {
                    nearest[kind]
                        .get(&site.depth)
                        .copied()
                        .or_else(|| resume.map(TagEnd::Resume))
                });
                visits.push((node, inherited_resume, Visit::Leave(replaced)));
                if let Some(child) = site.child {
                    visits.push((child, resume, Visit::Enter));
                }
            },
            Visit::Leave(replaced) => {
                if let Some((kind, _)) = site.closer {
                    if let Some(previous) = replaced {
                        nearest[kind].insert(site.depth, previous);
                    } else {
                        nearest[kind].remove(&site.depth);
                    }
                }
                if let Some(sibling) = site.sibling {
                    visits.push((sibling, inherited_resume, Visit::Enter));
                }
            },
        }
    }
}

pub(super) struct FramedRegion {
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) kind: RegionKind,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum RegionKind {
    Comment,
    Raw,
    Tag,
}

pub(super) fn tag_region(
    body: &str,
    variable: bool,
    range: Range<usize>,
    raw_closers: &[(usize, usize)],
) -> Option<FramedRegion> {
    let keyword = body.trim_start_matches(|ch: char| ch.is_ascii_whitespace());
    let is_keyword = |name| {
        keyword
            .strip_prefix(name)
            .is_some_and(|tail| tail.bytes().all(|byte| byte.is_ascii_whitespace()))
    };
    let (end, kind) = if !variable && is_keyword("raw") {
        let closer = raw_closers.partition_point(|&(offset, _)| offset < range.end);
        (raw_closers.get(closer)?.1, RegionKind::Raw)
    } else if !variable && is_keyword("endraw") {
        return None;
    } else {
        (range.end, RegionKind::Tag)
    };
    Some(FramedRegion {
        start: range.start,
        end,
        kind,
    })
}

pub(super) struct RegionPaths {
    pub(super) next: Vec<usize>,
    pub(super) chains: Vec<Range<usize>>,
    pub(super) order: Vec<usize>,
}

impl RegionPaths {
    pub(super) fn new(regions: &[FramedRegion]) -> Self {
        let count = regions.len();
        let next: Vec<_> = regions
            .iter()
            .map(|region| regions.partition_point(|next| next.start < region.end))
            .collect();
        let mut sizes = vec![1; count];
        let mut largest = vec![count; count];
        for (node, &parent) in next
            .iter()
            .enumerate()
            .filter(|&(_, &parent)| parent < count)
        {
            sizes[parent] += sizes[node];
            let sibling = largest[parent];
            if sibling == count || sizes[node] > sizes[sibling] {
                largest[parent] = node;
            }
        }
        let mut chains = vec![0..0; count];
        let mut order = Vec::with_capacity(count);
        for node in (0..count).rev() {
            if !chains[node].is_empty() {
                continue;
            }
            let start = order.len();
            let mut link = node;
            while link < count {
                order.push(link);
                chains[link] = start..order.len();
                link = largest[link];
            }
        }
        Self {
            next,
            chains,
            order,
        }
    }

    pub(super) fn first_reaching(
        &self,
        regions: &[FramedRegion],
        mut node: usize,
        end: usize,
    ) -> Option<usize> {
        // Following the largest subtree keeps a chain contiguous in the index.
        // Stepping out of a chain at least doubles the subtree size.
        while let Some(chain) = self.chains.get(node) {
            let ancestors = &self.order[chain.clone()];
            let head = ancestors[0];
            if regions[head].end >= end {
                let matching = ancestors.partition_point(|&index| regions[index].end >= end);
                return Some(ancestors[matching - 1]);
            }
            node = self.next[head];
        }
        None
    }
}
