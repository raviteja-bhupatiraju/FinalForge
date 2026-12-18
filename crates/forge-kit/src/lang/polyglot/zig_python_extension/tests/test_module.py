"""Tests of the $ID module (written in Zig): `zig build test` builds it,
then runs them with pytest."""

import pytest

import $ID


def test_word_count():
    assert $ID.word_count("one two  three\n") == 3
    assert $ID.word_count("") == 0


def test_word_count_wants_a_str():
    with pytest.raises(TypeError):
        $ID.word_count(42)


def test_checksum_of_bytes_and_str_agree():
    # FNV-1a, 32 bits: the empty input is the offset basis.
    assert $ID.checksum(b"") == 2166136261
    assert $ID.checksum(b"hello") == 0x4F9F2CAB
    assert $ID.checksum("hello") == $ID.checksum(b"hello")
    assert $ID.checksum(bytearray(b"hello")) == $ID.checksum(memoryview(b"hello"))


def test_checksum_of_non_bytes_is_a_type_error():
    with pytest.raises(TypeError):
        $ID.checksum(3.5)


def test_stats():
    assert $ID.stats([1, 2, 3, 6]) == {"count": 4, "mean": 3.0, "min": 1.0, "max": 6.0}


def test_stats_of_an_empty_list_raises_value_error():
    with pytest.raises(ValueError, match="empty"):
        $ID.stats([])


def test_stats_of_non_numbers_raises_type_error():
    with pytest.raises(TypeError):
        $ID.stats([1, "two"])


def test_checksum_of_a_large_buffer():
    # Hashed with the GIL released; the result is the same.
    data = bytes(range(256)) * 4096
    assert $ID.checksum(data) == $ID.checksum(bytearray(data))


def test_stats_takes_any_iterable():
    assert $ID.stats(x * 1.5 for x in range(1, 4))["max"] == 4.5


def test_counter():
    c = $ID.Counter(5, step=2)
    assert c.increment() == 7
    assert c.increment() == 9
    assert c.value == 9
    assert repr(c) == "Counter(value=9, step=2)"
    c.reset()
    assert c.value == 5
    assert $ID.Counter().increment() == 1


def test_counter_value_is_read_only():
    with pytest.raises(AttributeError):
        $ID.Counter().value = 3


def test_counter_step_zero_raises_value_error():
    with pytest.raises(ValueError, match="step must not be 0"):
        $ID.Counter(step=0)


def test_counter_arguments_are_checked():
    with pytest.raises(TypeError):
        $ID.Counter("five")
