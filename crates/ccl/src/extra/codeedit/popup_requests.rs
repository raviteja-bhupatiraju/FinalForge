use super::*;

impl CodeEdit {
    /// Opaque hover and signature generations for rejecting asynchronous replies after dismissal.
    pub fn popup_request_epochs(&self) -> (u64, u64) {
        (self.hover_request_epoch, self.signature_request_epoch)
    }

    pub(super) fn cancel_hover_request(&mut self) {
        self.hover_request_epoch = self.hover_request_epoch.wrapping_add(1);
    }

    pub(super) fn cancel_signature_request(&mut self) {
        self.signature_request_epoch = self.signature_request_epoch.wrapping_add(1);
    }
}
