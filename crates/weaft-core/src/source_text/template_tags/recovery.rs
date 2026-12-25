use super::delimiters::{TagEnd, tag_body};
use super::frames::{
    FramedRegion, LexicalFrames, RegionKind, RegionPaths, resolve_tag_ends, tag_region,
};
use std::ops::Range;

pub(super) struct RecoveryIndex {
    quotes: Vec<(usize, Option<usize>)>,
    tags: Vec<(usize, Option<TagEnd>)>,
    newlines: Vec<usize>,
    regions: Vec<FramedRegion>,
    paths: RegionPaths,
}

impl RecoveryIndex {
    pub(super) fn new(source: &str) -> Self {
        let LexicalFrames {
            quotes,
            tag_openers,
            newlines,
            mut regions,
            raw_closers,
            mut sites,
        } = LexicalFrames::new(source);
        resolve_tag_ends(&mut sites);
        let tags = tag_openers
            .into_iter()
            .map(|(start, variable)| {
                let body = tag_body(source, start);
                let site = sites.partition_point(|site| site.offset >= body) - 1;
                let framing = sites[site].tags[usize::from(variable)];
                if let Some(TagEnd::Closed(end, after)) = framing {
                    regions.extend(tag_region(
                        &source[body..end],
                        variable,
                        start..after,
                        &raw_closers,
                    ));
                }
                (start, framing)
            })
            .collect();
        regions.sort_unstable_by_key(|region| region.start);
        let paths = RegionPaths::new(&regions);
        Self {
            quotes,
            tags,
            newlines,
            regions,
            paths,
        }
    }

    pub(super) fn tag_end(&self, start: usize) -> Option<TagEnd> {
        let index = self
            .tags
            .binary_search_by_key(&start, |&(opener, _)| opener)
            .ok()?;
        self.tags[index].1
    }

    pub(super) fn resume(&self, source: &str, mut cursor: usize, limit: usize) -> Option<usize> {
        let primary_region = self.regions.partition_point(|region| region.start < limit);
        let primary_raw = self
            .regions
            .get(primary_region)
            .filter(|region| region.start == limit && region.kind == RegionKind::Raw);
        while cursor < limit {
            let quote = self.quotes.partition_point(|&(start, _)| start < cursor);
            let next_quote = self.quotes.get(quote).filter(|&&(start, _)| start < limit);
            let gap_end = next_quote.map_or(limit, |&(start, _)| start);
            let region = self.regions.partition_point(|region| region.start < cursor);
            if let Some(comment) = self.regions[region..]
                .iter()
                .take_while(|region| region.start < gap_end)
                .find(|region| region.kind == RegionKind::Comment)
            {
                // A comment opening outside a quote owns its contents, including any resume.
                if comment.end > limit {
                    return Some(comment.start);
                }
                cursor = comment.end;
                continue;
            }
            let &(start, end) = next_quote?;
            let end = end.filter(|&end| end <= limit)?;
            let quote_end = end - 1;
            let mut index = self.regions.partition_point(|region| region.start <= start);
            while let Some(region) = self
                .regions
                .get(index)
                .filter(|region| region.start < quote_end)
            {
                if region.end > quote_end {
                    let raw_owns_closer = primary_raw.is_some_and(|raw| {
                        raw.start < region.end
                            && raw.end >= region.end
                            && !self.has_newline(start..raw.end)
                            && continues_quoted_expression(&source[end..raw.start])
                    });
                    if !raw_owns_closer && !self.closer_has_owner(primary_region, end, region) {
                        return Some(region.start);
                    }
                    break;
                }
                index = self.paths.next[index];
            }
            cursor = end;
        }
        None
    }

    fn closer_has_owner(&self, first: usize, quote_after: usize, candidate: &FramedRegion) -> bool {
        let Some(owner) = self
            .paths
            .first_reaching(&self.regions, first, candidate.end)
        else {
            return false;
        };
        let region = &self.regions[owner];
        if region.start >= candidate.end {
            return false;
        }
        (region.end == candidate.end && region.kind == candidate.kind)
            || owner != first
            || self.has_newline(quote_after..region.start)
    }

    fn has_newline(&self, range: Range<usize>) -> bool {
        let first = self
            .newlines
            .partition_point(|&offset| offset < range.start);
        self.newlines
            .get(first)
            .is_some_and(|&offset| offset < range.end)
    }
}

fn continues_quoted_expression(gap: &str) -> bool {
    let gap = gap.trim_ascii_start();
    // A bare opening parenthesis suggests interruption; its contents may be comment prose.
    gap.starts_with(['+', '-', '*', '/', '%', '~', '|'])
        || ["and", "or", "in", "==", "!=", "<=", ">=", "<", ">"]
            .into_iter()
            .any(|operator| {
                gap.strip_prefix(operator)
                    .and_then(|rest| rest.trim_ascii_start().strip_prefix('('))
                    .is_some_and(|rest| rest.trim_ascii_start().is_empty())
            })
}
