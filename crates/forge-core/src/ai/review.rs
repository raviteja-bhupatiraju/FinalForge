//! The review of an edit the assistant proposes: the file's text before
//! and after, its hunks, and the user's decision on each (accept or
//! reject); the text the accepted hunks make.

use std::path::PathBuf;

use crate::vcs::diff::{self, Hunk};

/// One proposed edit of a file.
#[derive(Clone, Debug)]
pub struct Review {
    pub path: PathBuf,
    pub old: String,
    pub new: String,
    pub hunks: Vec<Hunk>,
    /// `None`: not decided yet.
    pub decisions: Vec<Option<bool>>,
}

impl Review {
    pub fn new(path: PathBuf, old: String, new: String) -> Self {
        let hunks = diff::diff_texts(&old, &new);
        let decisions = vec![None; hunks.len()];
        Review {
            path,
            old,
            new,
            hunks,
            decisions,
        }
    }

    pub fn decide(&mut self, hunk: usize, accept: bool) {
        if let Some(d) = self.decisions.get_mut(hunk) {
            *d = Some(accept);
        }
    }

    pub fn decide_all(&mut self, accept: bool) {
        for d in &mut self.decisions {
            if d.is_none() {
                *d = Some(accept);
            }
        }
    }

    pub fn is_decided(&self) -> bool {
        self.decisions.iter().all(Option::is_some)
    }

    pub fn accepted(&self) -> usize {
        self.decisions.iter().filter(|d| **d == Some(true)).count()
    }

    /// The old text with the accepted hunks applied (undecided ones are
    /// left out).  Line ends follow the new text's; a final newline is
    /// kept as the old text had it (the new one's when every hunk is
    /// taken).
    pub fn result(&self) -> String {
        if self.hunks.is_empty() {
            return self.old.clone();
        }
        if self.decisions.iter().all(|d| *d == Some(true)) {
            return self.new.clone();
        }
        if self.decisions.iter().all(|d| *d != Some(true)) {
            return self.old.clone();
        }
        let (o, n) = (diff::lines(&self.old), diff::lines(&self.new));
        let mut out: Vec<&str> = Vec::new();
        let mut at = 0;
        for (h, d) in self.hunks.iter().zip(&self.decisions) {
            out.extend(&o[at..h.old_start]);
            if *d == Some(true) {
                out.extend(&n[h.new_start..h.new_start + h.new_len]);
            } else {
                out.extend(&o[h.old_start..h.old_start + h.old_len]);
            }
            at = h.old_start + h.old_len;
        }
        out.extend(&o[at..]);
        let mut s = out.join("\n");
        if self.old.ends_with('\n') || self.old.is_empty() && self.new.ends_with('\n') {
            s.push('\n');
        }
        s
    }

    /// What the tool tells the model.
    pub fn outcome(&self, rel: &str) -> Result<String, String> {
        let n = self.hunks.len();
        let a = self.accepted();
        if n == 0 {
            return Ok(format!("{rel}: no change was needed."));
        }
        if a == 0 {
            return Err(format!(
                "The user rejected the change to {rel} (nothing was written). Ask what they want instead, or try another way."
            ));
        }
        if a == n {
            return Ok(format!(
                "The user accepted the change to {rel} ({n} hunk{}); it is saved.",
                if n == 1 { "" } else { "s" }
            ));
        }
        Ok(format!(
            "The user accepted {a} of {n} hunks of the change to {rel} and rejected the others; read_file shows the text now."
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hunks_accept_and_reject_separately() {
        let old = "a\nb\nc\nd\ne\n".to_string();
        let new = "a\nB\nc\nd\nE\nf\n".to_string();
        let mut r = Review::new("x.rs".into(), old.clone(), new.clone());
        assert_eq!(r.hunks.len(), 2);
        r.decide(0, true);
        assert!(!r.is_decided());
        r.decide(1, false);
        assert_eq!(r.result(), "a\nB\nc\nd\ne\n");
        assert!(r.outcome("x.rs").unwrap().contains("1 of 2"));
        r.decide(1, true);
        assert_eq!(r.result(), new);
        r.decisions = vec![Some(false), Some(false)];
        assert_eq!(r.result(), old);
        assert!(r.outcome("x.rs").is_err());
        let mut all = Review::new("y".into(), old.clone(), new.clone());
        all.decide_all(true);
        assert_eq!(all.result(), new);
    }
}
