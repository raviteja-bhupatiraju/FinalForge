//! Opening a project made with Final Forge 0.1.0, which named the component library RCL: the IDE offers once
//! to update it to CCL ([`crate::ccl_upgrade`]), listing the files and keeping a copy of each.

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use super::*;
use crate::ccl_upgrade::Upgrade;
use crate::designer::workspace;

/// How many files the question names before "and N more".
const LISTED: usize = 20;

thread_local! {
    /// Projects whose update was declined in this session: they are not asked about again until a restart.
    static DECLINED: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
}

impl Ide {
    /// Asks whether to update the project in `dir` when it still uses the old name; nothing changes on No.
    pub fn offer_ccl_upgrade(&mut self, app: &mut App, dir: &Path) {
        if DECLINED.with(|d| d.borrow().iter().any(|p| workspace::same_path(p, dir))) {
            return;
        }
        let dex = crate::designer::templates::android_host_dex();
        let Some(up) = Upgrade::plan(dir, &[("rcl-host.dex", dex)]) else {
            return;
        };
        let files = up.listing();
        let more = files.len().saturating_sub(LISTED);
        let mut list = files
            .iter()
            .take(LISTED)
            .map(|f| format!("  {f}"))
            .collect::<Vec<_>>()
            .join("\n");
        if more > 0 {
            list.push_str(&format!("\n  and {more} more"));
        }
        let backup = up.backup_dir();
        let msg = format!(
            "This project was made with Final Forge 0.1.0, when the component library was named RCL. It is now \
             CCL (Common Component Library), and the project builds only after its files use the new name.\n\n\
             Update these {} files? A copy of each goes to {} first.\n\n{list}",
            files.len(),
            backup.display()
        );
        let answer = app.message_dlg(
            "Update the project to CCL",
            &msg,
            MsgDlgType::Confirmation,
            MsgDlgButtons::of(&[MsgDlgBtn::Yes, MsgDlgBtn::No]),
        );
        if answer != ModalResult::Yes {
            DECLINED.with(|d| d.borrow_mut().push(dir.to_path_buf()));
            self.set_status(
                app,
                "The project still names RCL, so it does not build with this version. Final Forge asks again \
                 the next time it starts.",
            );
            return;
        }
        match up.apply(&backup) {
            Ok(()) => self.set_status(
                app,
                format!(
                    "Updated {} files to CCL; the old versions are in {}.",
                    files.len(),
                    backup.display()
                ),
            ),
            Err(e) => self.set_status(
                app,
                format!(
                    "Could not update the project to CCL: {e}. Copies of the files are in {}.",
                    backup.display()
                ),
            ),
        }
    }
}
