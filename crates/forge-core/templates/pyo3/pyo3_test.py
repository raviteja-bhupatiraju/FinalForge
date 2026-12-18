"""Tests of the $ID module: `maturin develop` builds it, then `pytest`."""

import pytest

import $ID


def test_sum_as_string():
    assert $ID.sum_as_string(2, 3) == "5"


def test_sorted_at_least_filters_and_sorts():
    assert $ID.sorted_at_least([5.0, 1.0, 3.5, 2.0], 2.0) == [2.0, 3.5, 5.0]


def test_sorted_at_least_takes_ints():
    assert $ID.sorted_at_least([3, 1, 2], 2) == [2.0, 3.0]


def test_mean():
    assert $ID.mean([1, 2, 3, 4]) == pytest.approx(2.5)


def test_mean_of_an_empty_list_raises_value_error():
    with pytest.raises(ValueError, match="empty"):
        $ID.mean([])


def test_word_counts():
    assert $ID.word_counts("The cat and the hat.") == {"the": 2, "cat": 1, "and": 1, "hat": 1}


def test_counter():
    counter = $ID.Counter(10, step=5)
    assert counter.value == 10
    assert counter.increment() == 15
    assert counter.increment() == 20
    assert repr(counter) == "Counter(value=20, step=5)"
    counter.reset()
    assert counter.value == 10


def test_counter_defaults():
    counter = $ID.Counter()
    counter.increment()
    assert counter.value == 1


def test_counter_rejects_a_zero_step():
    with pytest.raises(ValueError):
        $ID.Counter(step=0)


def test_value_is_read_only():
    with pytest.raises(AttributeError):
        $ID.Counter().value = 3
