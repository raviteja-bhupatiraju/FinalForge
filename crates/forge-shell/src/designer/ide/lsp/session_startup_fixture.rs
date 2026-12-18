use super::*;
use ccl::widgetsets::text::TextWidgetset;
use std::sync::{Mutex, mpsc};

type Gate = (PathBuf, mpsc::Sender<()>, mpsc::Receiver<Option<PathBuf>>);
static GATES: Mutex<Vec<Gate>> = Mutex::new(Vec::new());

struct ShadowLanguage(&'static str);

impl Language for ShadowLanguage {
    fn id(&self) -> &'static str {
        self.0
    }
    fn name(&self) -> &'static str {
        "Startup test shadow"
    }
    fn extensions(&self) -> &'static [&'static str] {
        &[]
    }
    fn project_markers(&self) -> &'static [&'static str] {
        &[]
    }
    fn is_project(&self, path: &Path) -> bool {
        path.file_name()
            .and_then(|name| name.to_str())
            .is_some_and(|name| name.starts_with("forge-root-preparation-"))
    }
    fn comments(&self) -> langs::Comments {
        langs::Comments {
            line: "//",
            block: None,
        }
    }
    fn highlighting(&self) -> ccl::extra::CodeLanguage {
        ccl::extra::CodeLanguage::None
    }
    fn server(&self) -> Option<&dyn langs::LanguageServer> {
        (self.0 == "startup-test-server").then_some(&ShadowServer)
    }
    fn rust_root_for(&self, path: &Path) -> Option<PathBuf> {
        let gate = {
            let mut gates = GATES.lock().unwrap();
            let i = gates.iter().position(|(p, _, _)| p == path)?;
            gates.remove(i)
        };
        gate.1.send(()).unwrap();
        gate.2.recv_timeout(Duration::from_secs(5)).unwrap()
    }
}

struct ShadowServer;

impl langs::LanguageServer for ShadowServer {
    fn name(&self) -> &'static str {
        "test analyzer"
    }
    fn command(&self, _: &langs::ToolPaths) -> Option<(PathBuf, Vec<String>)> {
        None
    }
}

pub(super) struct Fixture {
    pub(super) app: App,
    pub(super) ide: Handle<Ide>,
    pub(super) path: PathBuf,
    pub(super) entered: mpsc::Receiver<()>,
    pub(super) release: mpsc::Sender<Option<PathBuf>>,
}

impl Fixture {
    pub(super) fn new(name: &str) -> Self {
        langs::register(&ShadowLanguage("startup-test-shadow"));
        let (project, file) = name.split_once('/').unwrap_or((name, "helper"));
        let path = std::env::temp_dir()
            .join(format!("forge-root-preparation-{project}"))
            .join(format!("{file}.rs"));
        let (entry, entered) = mpsc::channel();
        let (release, wait) = mpsc::channel();
        GATES.lock().unwrap().push((path.clone(), entry, wait));
        let mut app = App::new(Box::new(
            TextWidgetset::scripted(Vec::<String>::new()).silent(),
        ));
        let ide = Ide::open(&mut app, None);
        app.with_taken_as::<Ide, _>(ide, |app, ide| {
            ide.new_doc(
                app,
                &path,
                crate::designer::textfile::decode(b"pub fn helper() {}\n"),
            );
        })
        .unwrap();
        Self {
            app,
            ide,
            path,
            entered,
            release,
        }
    }

    pub(super) fn start(&mut self) {
        self.app
            .with_taken_as::<Ide, _>(self.ide, |app, ide| {
                ide.prepare_rust_root(app, &self.path);
            })
            .unwrap();
    }

    pub(super) fn pump_until(&mut self, done: impl Fn(&Ide) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !done(&self.app[self.ide]) {
            assert!(Instant::now() < deadline, "UI completion was not delivered");
            self.app.pump(1);
            std::thread::yield_now();
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        GATES
            .lock()
            .unwrap()
            .retain(|(path, _, _)| path != &self.path);
    }
}

pub(super) fn register_server() {
    langs::register(&ShadowLanguage("startup-test-server"));
}

pub(super) struct GateControl {
    path: PathBuf,
    pub(super) entered: mpsc::Receiver<()>,
    pub(super) release: mpsc::Sender<Option<PathBuf>>,
}

pub(super) fn gate(path: &Path) -> GateControl {
    let (entry, entered) = mpsc::channel();
    let (release, wait) = mpsc::channel();
    GATES
        .lock()
        .unwrap()
        .push((path.to_path_buf(), entry, wait));
    GateControl {
        path: path.to_path_buf(),
        entered,
        release,
    }
}

impl Drop for GateControl {
    fn drop(&mut self) {
        GATES
            .lock()
            .unwrap()
            .retain(|(path, _, _)| path != &self.path);
    }
}
