fn k(a: i32, xs: &[i32]) -> i32 { let n = a; xs.iter().map(|v| v + n).sum::<i32>() + a + G }
#[derive(Debug)]
struct Point<'a> { name: &'a str, x: f64 }
impl<'a> Point<'a> {
    fn show(&self) -> String { format!("{} {}", self.name, self.x) } // c
}
