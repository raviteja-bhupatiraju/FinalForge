//! Event handlers of MainForm (main_form.rfm).
//!
//! Final Forge adds a method here when you double-click an event;
//! the rest of the file is yours.  `#[ccl::handlers]` registers the
//! methods under the names the `.rfm` uses (`register(&mut
//! app.methods)`, before loading the form).

#![allow(unused_variables, unused_imports)]

use ccl::prelude::*;

ccl::form! {
    /// The form's components by their designer names (Final Forge keeps
    /// this list up to date): `self.Edit1()` is the control.
    pub MainForm in "main_form.rfm" {
        MainMenu1: MainMenu,
        FileMenu: MenuItem,
        ExitItem: MenuItem,
        TasksMenu: MenuItem,
        DeleteItem: MenuItem,
        ClearDoneItem: MenuItem,
        HelpMenu: MenuItem,
        AboutItem: MenuItem,
        TopPanel: Panel,
        TaskEdit: Edit,
        AddButton: Button,
        StatusBar1: StatusBar,
        BottomPanel: Panel,
        DeleteButton: Button,
        ClearDoneButton: Button,
        TaskList: ccl::checklst::CheckListBox,
        TrayMenu: PopupMenu,
        ShowItem: MenuItem,
        TraySeparator: MenuItem,
        QuitItem: MenuItem,
        TrayIcon1: TrayIcon,
    }
}

#[ccl::handlers]
impl MainForm {
    /// Handles `OnClose`.
    fn form_close(&mut self, sender: &mut Form, args: &mut CloseArgs) {
        self.tasks_changed(true);
    }

    /// Handles `OnCreate`.
    fn form_create(&mut self, sender: &mut Form) {
        for (done, task) in load_tasks() {
            let list = self.TaskList();
            let i = list.add(task);
            list.set_checked(i, done);
        }
        self.tasks_changed(false);
    }

    /// Handles `OnClick`.
    fn exit_item_click(&mut self, sender: &mut MenuItem) {
        let form = self.controls().form;
        self.close_form(form);
    }

    /// Handles `OnClick`.
    fn delete_click(&mut self, sender: &mut dyn Component) {
        let list = self.TaskList();
        if let Ok(i) = usize::try_from(list.item_index()) {
            list.delete(i);
            list.set_item_index(i.min(list.items().count().saturating_sub(1)) as i32);
        }
        self.tasks_changed(true);
    }

    /// Handles `OnClick`.
    fn clear_done_click(&mut self, sender: &mut dyn Component) {
        let list = self.TaskList();
        for i in list.checked_indexes().into_iter().rev() {
            list.delete(i);
        }
        self.tasks_changed(true);
    }

    /// Handles `OnClick`.
    fn about_item_click(&mut self, sender: &mut MenuItem) {
        self.show_message("To Do\n\nA sample of Final Forge: a check list kept in a file, a menu, a status bar and a tray icon.");
    }

    /// Handles `OnClick`.
    fn add_button_click(&mut self, sender: &mut Button) {
        let task = self.TaskEdit().text().trim().to_string();
        if task.is_empty() {
            return;
        }
        let list = self.TaskList();
        let i = list.add(task);
        list.set_item_index(i as i32);
        self.TaskEdit().set_text("");
        let edit = self.controls().TaskEdit;
        self.set_focus(edit.id());
        self.tasks_changed(true);
    }

    /// Handles `OnClickCheck`.
    fn task_list_click_check(
        &mut self,
        sender: &mut ccl::checklst::CheckListBox,
        args: &mut ccl::checklst::CheckItemArgs,
    ) {
        let tasks = tasks_of(sender);
        self.show_tasks(&tasks, true);
    }

    /// Handles `OnClick`.
    fn show_item_click(&mut self, sender: &mut dyn Component) {
        let form = self.controls().form;
        self.show_form(form);
    }
}

/// The tasks file: `todo.txt` in the user's data folder.
fn tasks_file() -> std::path::PathBuf {
    let base = std::env::var_os("APPDATA")
        .or_else(|| std::env::var_os("XDG_DATA_HOME"))
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::PathBuf::from(std::env::var_os("HOME").unwrap_or_default())
                .join(".local")
                .join("share")
        });
    base.join("ccl-todo").join("todo.txt")
}

/// The saved tasks: `[x] done` and `[ ] to do`, one per line.
fn load_tasks() -> Vec<(bool, String)> {
    let text = std::fs::read_to_string(tasks_file()).unwrap_or_default();
    text.lines()
        .filter_map(|l| match l.split_at_checked(4) {
            Some(("[x] ", t)) => Some((true, t.to_string())),
            Some(("[ ] ", t)) => Some((false, t.to_string())),
            _ => (!l.trim().is_empty()).then(|| (false, l.trim().to_string())),
        })
        .collect()
}

/// The tasks of the list: done or not, and the text.
fn tasks_of(list: &ccl::checklst::CheckListBox) -> Vec<(bool, String)> {
    list.items()
        .to_vec()
        .into_iter()
        .enumerate()
        .map(|(i, t)| (list.checked(i), t))
        .collect()
}

// Not handlers (no `#[ccl::handlers]`): the form's own methods.
impl MainForm {
    /// The list changed: counts what is left and saves it.
    fn tasks_changed(&mut self, save: bool) {
        let tasks = tasks_of(self.TaskList());
        self.show_tasks(&tasks, save);
    }

    /// Shows what is left (status bar, tray hint) and saves `tasks`.
    fn show_tasks(&mut self, tasks: &[(bool, String)], save: bool) {
        let left = tasks.iter().filter(|(done, _)| !done).count();
        let status = match (tasks.len(), left) {
            (0, _) => "Nothing to do. Type a task and press Enter.".to_string(),
            (n, 0) => format!("All {n} done."),
            (n, l) => format!("{l} of {n} left."),
        };
        self.StatusBar1().set_simple_text(&status);
        self.TrayIcon1().set_hint(format!("To Do: {status}"));
        if save {
            let text: String = tasks
                .iter()
                .map(|(done, t)| format!("[{}] {t}\n", if *done { 'x' } else { ' ' }))
                .collect();
            let file = tasks_file();
            let saved = file
                .parent()
                .map_or(Ok(()), std::fs::create_dir_all)
                .and_then(|_| std::fs::write(&file, text));
            if let Err(e) = saved {
                self.StatusBar1()
                    .set_simple_text(&format!("Could not save {}: {e}", file.display()));
            }
        }
    }
}
