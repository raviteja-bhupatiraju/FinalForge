//! $NAME: runs Rhai scripts.  `engine` registers the Rust type and
//! functions scripts can use; scripts/main.rhai uses them.

use rhai::{Engine, Scope};

/// A point: a Rust type scripts make with `point(x, y)` and use.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Point {
    x: f64,
    y: f64,
}

/// A script engine that knows `Point` and the program's functions.
fn engine() -> Engine {
    let mut engine = Engine::new();
    engine
        .register_type_with_name::<Point>("Point")
        .register_fn("point", |x: f64, y: f64| Point { x, y })
        .register_get_set("x", |p: &mut Point| p.x, |p: &mut Point, v: f64| p.x = v)
        .register_get_set("y", |p: &mut Point| p.y, |p: &mut Point, v: f64| p.y = v)
        .register_fn("distance", |a: Point, b: Point| ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt())
        .register_fn("to_string", |p: &mut Point| format!("({}, {})", p.x, p.y))
        .register_fn("square", |n: i64| n * n);
    engine
}

fn main() {
    let path = std::env::args().nth(1).unwrap_or_else(|| "scripts/main.rhai".into());
    // Variables the script starts with.
    let mut scope = Scope::new();
    scope.push_constant("app_name", "$NAME".to_string());
    if let Err(e) = engine().run_file_with_scope(&mut scope, path.clone().into()) {
        eprintln!("{path}: {e}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_call_rust_functions() {
        assert_eq!(engine().eval::<i64>("square(7) + 1").unwrap(), 50);
        assert_eq!(engine().eval::<f64>("distance(point(0.0, 0.0), point(3.0, 4.0))").unwrap(), 5.0);
    }

    #[test]
    fn scripts_change_rust_values() {
        let p = engine().eval::<Point>("let p = point(1.0, 2.0); p.x += 10.0; p").unwrap();
        assert_eq!(p, Point { x: 11.0, y: 2.0 });
    }

    #[test]
    fn errors_say_where() {
        let e = engine().eval::<i64>("let a = 1;\nsquare(a, 2)").unwrap_err();
        assert!(e.to_string().contains("line 2"), "{e}");
    }

    #[test]
    fn the_sample_script_runs() {
        let mut scope = Scope::new();
        scope.push_constant("app_name", "test".to_string());
        engine().run_with_scope(&mut scope, include_str!("../scripts/main.rhai")).unwrap();
    }
}
