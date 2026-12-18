use super::*;

impl CodeEdit {
    pub(super) fn duplicate_selection(&mut self, app: &mut App) {
        if self.sels().iter().all(Selection::is_empty) {
            self.copy_lines(app, false);
            return;
        }
        self.edit_selections(app, EditKind::Other, |me, s| {
            let r = s.range();
            let end = me.to_char(r.end);
            let text = me.text_in(r);
            let len = isize::try_from(text.chars().count()).unwrap_or(isize::MAX);
            let (anchor, caret) = if s.anchor <= s.caret {
                (0, len)
            } else {
                (len, 0)
            };
            (end, end, text, anchor, caret)
        });
    }
}
