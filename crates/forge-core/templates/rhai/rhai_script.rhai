// A Rhai script, run by $NAME (cargo run -- scripts/main.rhai).
// point, distance and square are Rust functions the program registers;
// app_name is a constant it sets.

print(`Hello from ${app_name}!`);

fn fizzbuzz(n) {
    if n % 15 == 0 { "FizzBuzz" } else if n % 3 == 0 { "Fizz" } else if n % 5 == 0 { "Buzz" } else { `${n}` }
}

let words = [];
for n in 1..=15 {
    words.push(fizzbuzz(n));
}
print(words);

let a = point(0.0, 0.0);
let b = point(3.0, 4.0);
print(`distance from ${a} to ${b}: ${distance(a, b)}`);
b.x += 3.0;
print(`after moving b to ${b}: ${distance(a, b)}`);
print(`7 squared is ${square(7)}`);
