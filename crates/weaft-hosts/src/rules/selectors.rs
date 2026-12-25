//! Selector resolution: profiles, severity overrides and ignore sets.

use std::collections::{BTreeMap, BTreeSet};

use super::table::find_rule;
use super::{Alias, Category, ConfigIssue, Level, Rule, Scope, Status, by_code};

/// Profiles shared by both lint invocations.
pub const PROFILES: &[&str] = &["portable", "authoring"];

/// Find a profile required by an exact or category selector that cannot run yet.
pub fn inactive_profile(selector: &str, active: &[&str]) -> Option<&'static str> {
    let profile =
        match Category::from_prefix(selector).or_else(|| by_code(selector).map(Rule::category)) {
            Some(Category::Guidelines) => "authoring",
            Some(Category::AgentSkills) => "portable",
            _ => return None,
        };
    (!active.contains(&profile)).then_some(profile)
}

/// Selector precedence within a level map.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Specificity {
    All,
    Category,
    Exact,
}

/// Selector lookup shared by level maps and ignore sets.
struct Resolver<'a> {
    table: &'a [&'static Rule],
    scope: Scope,
    aliases: &'a [Alias],
    issues: Vec<ConfigIssue>,
}

impl Resolver<'_> {
    /// Expands a selector and records its notices and errors.
    fn expand(&mut self, key: &str) -> (Specificity, Vec<&'static Rule>) {
        if key == "WL" {
            return (Specificity::All, self.select_group(key, None));
        }
        if let Some(category) = Category::from_prefix(key) {
            return (
                Specificity::Category,
                self.select_group(key, Some(category)),
            );
        }
        let matches = if let Some(rule) = find_rule(self.table, key) {
            self.select_id(key, Some(rule)).into_iter().collect()
        } else if let Some(alias) = self
            .aliases
            .iter()
            .find(|alias| self.scope.accepts_legacy_aliases() && alias.name == key)
        {
            self.issues.push(ConfigIssue::Alias {
                key: key.into(),
                codes: alias.codes.to_vec(),
            });
            let mut seen = BTreeSet::new();
            alias
                .codes
                .iter()
                .filter_map(|code| self.select_id(key, find_rule(self.table, code)))
                .filter(|rule| seen.insert(rule.code()))
                .collect()
        } else {
            self.select_id(key, None).into_iter().collect()
        };
        (Specificity::Exact, matches)
    }

    /// Broad selectors only apply to configurable live rules of this tool.
    fn select_group(&mut self, key: &str, category: Option<Category>) -> Vec<&'static Rule> {
        let matches: Vec<_> = self
            .table
            .iter()
            .copied()
            .filter(|rule| {
                self.scope.includes(rule)
                    && rule.is_live()
                    && rule.configurable()
                    && category.is_none_or(|category| rule.category() == category)
            })
            .collect();
        if matches.is_empty() {
            self.issues.push(ConfigIssue::NoOpSelector {
                key: key.into(),
                reason: "No live, configurable rules in this group belong to this tool.",
            });
        }
        matches
    }

    /// Exact selectors can refer to rules that have moved or retired.
    fn select_id(&mut self, key: &str, rule: Option<&'static Rule>) -> Option<&'static Rule> {
        let Some(rule) = rule else {
            self.issues.push(ConfigIssue::Unknown { key: key.into() });
            return None;
        };
        if !self.scope.includes(rule) {
            self.issues.push(ConfigIssue::OtherOwner {
                key: key.into(),
                owner: rule.owner(),
            });
            return None;
        }
        let rule = match rule.status() {
            Status::Live => rule,
            Status::Retired => {
                self.issues.push(ConfigIssue::Retired { key: key.into() });
                return None;
            },
            Status::Redirect(to) => {
                self.issues.push(ConfigIssue::Redirected {
                    key: key.into(),
                    to,
                });
                let target = find_rule(self.table, to).filter(|target| {
                    target.owner() == rule.owner()
                        && target.is_live()
                        && self.scope.includes(target)
                });
                let Some(target) = target else {
                    self.issues.push(ConfigIssue::Unknown { key: to.into() });
                    return None;
                };
                target
            },
        };
        if !rule.configurable() {
            self.issues.push(ConfigIssue::NotConfigurable {
                key: key.into(),
                code: rule.code(),
            });
            return None;
        }
        Some(rule)
    }
}

/// Resolved level overrides, with configuration issues in input order.
pub struct LevelResolution {
    levels: BTreeMap<&'static str, Level>,
    issues: Vec<ConfigIssue>,
}

impl LevelResolution {
    /// Returns the most specific configured level for the rule.
    pub fn level_for(&self, rule: &Rule) -> Option<Level> {
        self.levels.get(rule.code()).copied()
    }

    /// Returns the issues encountered during resolution.
    pub fn issues(&self) -> &[ConfigIssue] {
        &self.issues
    }
}

/// Resolves severity overrides. Exact IDs take precedence over categories and `WL`.
pub fn resolve_levels(
    table: &[&'static Rule],
    scope: impl Into<Scope>,
    aliases: &[Alias],
    entries: &[(String, Level)],
) -> LevelResolution {
    let mut resolver = Resolver {
        table,
        scope: scope.into(),
        aliases,
        issues: Vec::new(),
    };
    let mut selected: BTreeMap<_, (Specificity, &str, Level)> = BTreeMap::new();
    for (key, level) in entries {
        let (specificity, rules) = resolver.expand(key);
        for rule in rules {
            let code = rule.code();
            match selected.get(code) {
                Some(&(Specificity::Exact, first, _)) if specificity == Specificity::Exact => {
                    resolver.issues.push(ConfigIssue::Conflict {
                        first: first.into(),
                        second: key.clone(),
                        code,
                    });
                },
                Some(&(previous, _, _)) if previous > specificity => {},
                _ => {
                    selected.insert(code, (specificity, key, *level));
                },
            }
        }
    }
    LevelResolution {
        levels: selected
            .into_iter()
            .map(|(code, (_, _, level))| (code, level))
            .collect(),
        issues: resolver.issues,
    }
}

/// Resolved set of rule IDs, with configuration issues in input order.
pub struct SetResolution {
    codes: BTreeSet<&'static str>,
    issues: Vec<ConfigIssue>,
}

impl SetResolution {
    /// Returns whether any selector selected the rule.
    pub fn contains(&self, rule: &Rule) -> bool {
        self.codes.contains(rule.code())
    }

    /// Returns the issues encountered during resolution.
    pub fn issues(&self) -> &[ConfigIssue] {
        &self.issues
    }
}

/// Resolves a set of selectors by taking the union of their matches.
pub fn resolve_set(
    table: &[&'static Rule],
    scope: impl Into<Scope>,
    aliases: &[Alias],
    keys: &[String],
) -> SetResolution {
    let mut resolver = Resolver {
        table,
        scope: scope.into(),
        aliases,
        issues: Vec::new(),
    };
    let codes = keys
        .iter()
        .flat_map(|key| resolver.expand(key).1)
        .map(Rule::code)
        .collect();
    SetResolution {
        codes,
        issues: resolver.issues,
    }
}
