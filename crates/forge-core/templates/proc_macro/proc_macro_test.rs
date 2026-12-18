use $ID::Describe;

#[derive(Describe)]
#[allow(dead_code)]
struct Point {
    x: i32,
    y: i32,
}

#[test]
fn it_describes_the_fields() {
    assert_eq!(Point::describe(), "Point { x, y }");
}
