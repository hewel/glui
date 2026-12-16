use glui_runtime_core::Session;
use peniko::Blob;
use std::sync::Arc;

#[derive(Default)]
pub(crate) struct SiteFonts(Vec<Blob<u8>>);

impl SiteFonts {
    pub fn register(&mut self, session: &mut Session, bytes: &[u8]) -> usize {
        let blob = Blob::new(Arc::new(bytes.to_vec()));
        let count = session.register_fonts([blob.clone()]);
        if count != 0 {
            self.0.push(blob);
        }
        count
    }

    pub fn apply(&self, session: &mut Session) {
        session.register_fonts(self.0.iter().cloned());
    }
}
