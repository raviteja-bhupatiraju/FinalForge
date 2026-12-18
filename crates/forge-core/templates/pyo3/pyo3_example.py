"""Uses the $ID module (build it first: `maturin develop`)."""

import $ID

print("2 + 3 =", $ID.sum_as_string(2, 3))
print("mean:", $ID.mean([2.5, 3.5, 9.0]))
print("at least 3:", $ID.sorted_at_least([5, 1, 4, 3], 3))
print("words:", $ID.word_counts("To be, or not to be"))

counter = $ID.Counter(step=2)
for _ in range(3):
    counter.increment()
print(counter)

try:
    $ID.mean([])
except ValueError as e:
    print("ValueError:", e)
