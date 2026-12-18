"""Tests of the craw_ext module (written in Craw, exposed with PyO3): build it with scripts/build.sh
(build.ps1 on Windows), then run `pytest`. conftest.py puts dist/ on the import path."""

import threading

import pytest

import craw_ext


def test_word_count():
    assert craw_ext.word_count("a b  c") == 3
    assert craw_ext.word_count("") == 0
    assert craw_ext.word_count("  tabs\tand\nnew lines ") == 4


def test_word_count_wants_a_str():
    with pytest.raises(TypeError):
        craw_ext.word_count(42)


def test_checksum_is_fnv1a_32():
    assert craw_ext.checksum(b"") == 2166136261
    assert craw_ext.checksum(b"abc") == 0x1A47E90B
    assert craw_ext.checksum(b"hello") == 0x4F9F2CAB
    assert craw_ext.checksum(bytearray(b"hello")) == craw_ext.checksum(memoryview(b"hello"))


def test_checksum_of_a_str_is_a_type_error():
    with pytest.raises(TypeError):
        craw_ext.checksum("hello")


def test_stats():
    result = craw_ext.stats([1, 2, 3])
    assert result["mean"] == 2
    assert (result["min"], result["max"], result["count"]) == (1, 3, 3)
    assert craw_ext.stats([2.5, -1, 4]) == {"count": 3, "min": -1, "max": 4, "mean": pytest.approx(5.5 / 3)}


def test_stats_of_an_empty_list_raises_value_error():
    with pytest.raises(ValueError, match="empty"):
        craw_ext.stats([])


def test_stats_of_a_non_number_raises_value_error():
    with pytest.raises(ValueError, match="number"):
        craw_ext.stats([1, "two"])
    with pytest.raises(ValueError):
        craw_ext.stats([True])


def test_counter():
    counter = craw_ext.Counter(5)
    assert counter.value == 5
    assert counter.increment() == 6
    assert counter.increment() == 7
    assert repr(counter) == "Counter(value=7, step=1)"
    counter.reset()
    assert counter.value == 5


def test_counters_own_their_state():
    a, b = craw_ext.Counter(0, step=2), craw_ext.Counter(100)
    a.increment()
    assert (a.value, b.value) == (2, 100)


def test_counter_rejects_a_zero_step():
    with pytest.raises(ValueError, match="step"):
        craw_ext.Counter(step=0)


def test_value_is_read_only():
    with pytest.raises(AttributeError):
        craw_ext.Counter().value = 3


def test_functions_work_on_other_threads_but_a_counter_stays_on_its_own():
    counter = craw_ext.Counter()
    seen = {}

    def work():
        seen["words"] = craw_ext.word_count("one two")
        try:
            counter.increment()
        except BaseException as error:  # PyO3 raises for an unsendable object used elsewhere
            seen["error"] = error

    thread = threading.Thread(target=work)
    thread.start()
    thread.join()
    assert seen["words"] == 2
    assert "error" in seen
    assert counter.increment() == 1
