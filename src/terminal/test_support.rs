//! Keep real PTY threads out of GPUI's deterministic UI scheduler.
use gpui_terminal::{ExitReport, GridSize, PtyCommand, Result, TerminalSink, Transport};

pub(super) struct ShellTransport {
    sink: TerminalSink,
}

impl ShellTransport {
    pub(super) fn spawn(_: &PtyCommand, sink: TerminalSink) -> Result<Self> {
        Ok(Self { sink })
    }
}

impl Transport for ShellTransport {
    fn write(&mut self, bytes: &[u8]) -> Result<()> {
        self.sink.output(bytes);
        Ok(())
    }

    fn resize(&mut self, _: GridSize) -> Result<()> {
        Ok(())
    }

    fn terminate(&mut self) -> Result<()> {
        self.sink.exited(ExitReport::new(Some(0)));
        Ok(())
    }
}
