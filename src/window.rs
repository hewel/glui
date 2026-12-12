use std::rc::Rc;

use anyhow::{Context, Result};
use blitz_shell::{BlitzApplication, BlitzShellProxy, ControlFlow, EventLoop, WindowConfig};
use winit::dpi::LogicalSize;
use winit::window::WindowAttributes;

use crate::App;

#[cfg(feature = "gpu")]
mod renderer;

impl App<'_> {
    /// Run a native window on the calling UI thread. Prefer hardware Vello and
    /// fall back to CPU rendering without remounting the document.
    pub fn run(&self) -> Result<()> {
        let mount = self.mount()?;
        let error = Rc::clone(&mount.error);
        let event_loop = EventLoop::builder()
            .build()
            .context("creating native event loop")?;
        event_loop.set_control_flow(ControlFlow::Wait);
        let (proxy, queue) = BlitzShellProxy::new(event_loop.create_proxy());
        let mut app = BlitzApplication::new(proxy, queue);
        let attributes = WindowAttributes::default()
            .with_title(self.title)
            .with_decorations(self.decorations)
            .with_surface_size(LogicalSize::new(self.size.0, self.size.1));
        #[cfg(feature = "gpu")]
        let renderer = renderer::Renderer::new(
            event_loop.owned_display_handle(),
            app.proxy.clone(),
            mount.document().id(),
        );
        #[cfg(not(feature = "gpu"))]
        let renderer = anyrender_vello_cpu::VelloCpuWindowRenderer::new();
        app.add_window(WindowConfig::with_attributes(
            Box::new(mount),
            renderer,
            attributes,
        ));
        let result = event_loop.run_app(Box::new(app));
        if let Some(error) = error.take() {
            return Err(error);
        }
        result.context("running Blitz window")
    }
}
