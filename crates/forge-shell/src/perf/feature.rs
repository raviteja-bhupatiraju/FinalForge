//! Tools > Performance Report, and the stall detector's switch.
//!
//! The report (see [`super::report`]) is written to a text file in the
//! temporary folder and opened in a tab.  The detector starts when
//! `FINAL_FORGE_STALL_MS` is set or the feature setting `perf.stall_ms` has a
//! number of milliseconds (Tools > Stall Detector turns it on at 100 ms and
//! off again).

use std::time::Duration;

use crate::designer::ide::features::{CommandSpec, ExtCommand, IdeFeature};
use crate::designer::ide::{Ide, IdeCommand};
use ccl::prelude::App;

pub const REPORT: &str = "Perf.Report";
pub const STALLS: &str = "Perf.StallDetector";

const COMMANDS: &[CommandSpec] = &[
    CommandSpec::new(REPORT, "&Performance Report")
        .menu("&Tools")
        .group(40),
    CommandSpec::new(STALLS, "UI Stall &Detector (log blocks over 100 ms)")
        .menu("&Tools")
        .group(40)
        .check(),
];

#[derive(Default)]
pub struct PerfFeature;

impl IdeFeature for PerfFeature {
    fn id(&self) -> &'static str {
        "perf"
    }

    fn commands(&self) -> Vec<CommandSpec> {
        COMMANDS.to_vec()
    }

    fn setup(&mut self, ide: &mut Ide, app: &mut App) {
        super::mark_ui_thread();
        super::init_from_env();
        if !super::watchdog_running()
            && let Some(ms) = ide
                .feature_setting("perf.stall_ms")
                .and_then(|v| v.trim().parse::<u64>().ok())
                .filter(|ms| *ms > 0)
        {
            super::set_enabled(true);
            super::start_watchdog(Duration::from_millis(ms));
        }
        ide.set_command_checked(
            app,
            IdeCommand::Ext(ExtCommand(STALLS)),
            super::watchdog_running(),
        );
    }

    fn execute(&mut self, ide: &mut Ide, app: &mut App, cmd: &str) {
        match cmd {
            REPORT => {
                let path =
                    crate::tempdirs::private_temp_dir().join("final-forge-performance-report.txt");
                match std::fs::write(&path, super::report()) {
                    Ok(()) => {
                        ide.open_file(app, &path, None);
                    }
                    Err(e) => {
                        ide.set_status(app, format!("Could not write the performance report: {e}"))
                    }
                }
            }
            STALLS => {
                if super::watchdog_running() {
                    super::stop_watchdog();
                    ide.set_feature_setting(app, "perf.stall_ms", "");
                    ide.set_status(app, "UI stall detector off.");
                } else {
                    super::set_enabled(true);
                    super::start_watchdog(Duration::from_millis(100));
                    ide.set_feature_setting(app, "perf.stall_ms", "100");
                    ide.set_status(app, "UI stall detector on: blocks over 100 ms are logged to standard error and listed in the Performance Report.");
                }
                ide.set_command_checked(
                    app,
                    IdeCommand::Ext(ExtCommand(STALLS)),
                    super::watchdog_running(),
                );
            }
            _ => {}
        }
    }
}
