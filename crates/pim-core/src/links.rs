//! `pim://<section>/<uuid>` links between items, across sections.

use std::fmt;
use std::str::FromStr;

use uuid::Uuid;

use crate::model::Section;

pub const SCHEME: &str = "pim://";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Link {
    pub section: Section,
    pub id: Uuid,
}

impl fmt::Display for Link {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{SCHEME}{}/{}", self.section.as_str(), self.id)
    }
}

impl FromStr for Link {
    type Err = ();
    fn from_str(s: &str) -> Result<Link, ()> {
        let rest = s.strip_prefix(SCHEME).ok_or(())?;
        let (sec, id) = rest.split_once('/').ok_or(())?;
        Ok(Link {
            section: Section::parse(sec).ok_or(())?,
            id: Uuid::parse_str(id).map_err(|_| ())?,
        })
    }
}

/// Finds every well-formed `pim://` link in free text (e.g. pasted Markdown).
pub fn find_in_text(text: &str) -> Vec<Link> {
    let mut out = Vec::new();
    let mut rest = text;
    while let Some(pos) = rest.find(SCHEME) {
        let tail = &rest[pos..];
        let end = tail
            .find(|c: char| c.is_whitespace() || matches!(c, ')' | ']' | '>' | '"' | '\''))
            .unwrap_or(tail.len());
        if let Ok(l) = tail[..end].parse() {
            out.push(l);
        }
        rest = &tail[SCHEME.len()..];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_and_print() {
        let id = Uuid::now_v7();
        let l = Link { section: Section::Task, id };
        let s = l.to_string();
        assert_eq!(s, format!("pim://task/{id}"));
        assert_eq!(s.parse::<Link>(), Ok(l));
        assert!("pim://bogus/123".parse::<Link>().is_err());
        assert!("https://x".parse::<Link>().is_err());
    }

    #[test]
    fn find_links_in_markdown() {
        let a = Uuid::now_v7();
        let b = Uuid::now_v7();
        let md = format!("See [list](pim://memo/{a}) and <pim://journal/{b}>, not pim://note/xyz.");
        let found = find_in_text(&md);
        assert_eq!(
            found,
            vec![Link { section: Section::Memo, id: a }, Link { section: Section::Journal, id: b }]
        );
    }
}
