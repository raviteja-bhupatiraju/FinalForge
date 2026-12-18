"""Tests of the python_nim module (written in Nim): `nimble test` builds it,
then runs them with pytest."""

import pytest

import python_nim


def test_word_count():
    assert python_nim.word_count("one two  three\n") == 3
    assert python_nim.word_count("") == 0


def test_word_count_wants_a_str():
    with pytest.raises(TypeError):
        python_nim.word_count(42)


def test_checksum_of_bytes_and_str_agree():
    # FNV-1a, 32 bits: the empty input is the offset basis.
    assert python_nim.checksum(b"") == 2166136261
    assert python_nim.checksum(b"hello") == 0x4F9F2CAB
    assert python_nim.checksum("hello") == python_nim.checksum(b"hello")
    assert python_nim.checksum(bytearray(b"hello")) == python_nim.checksum(memoryview(b"hello"))


def test_checksum_of_non_bytes_is_a_type_error():
    with pytest.raises(TypeError):
        python_nim.checksum(3.5)


def test_stats():
    assert python_nim.stats([1, 2, 3, 6]) == {"count": 4, "mean": 3.0, "min": 1.0, "max": 6.0}


def test_stats_of_an_empty_list_raises_value_error():
    with pytest.raises(ValueError, match="empty"):
        python_nim.stats([])


def test_stats_of_non_numbers_raises_type_error():
    with pytest.raises(TypeError):
        python_nim.stats([1, "two"])


def test_counter():
    c = python_nim.Counter(5, step=2)
    assert c.increment() == 7
    assert c.increment() == 9
    assert c.value() == 9
    assert repr(c) == "Counter(value=9, step=2)"
    c.reset()
    assert c.value() == 5
    assert python_nim.Counter().increment() == 1


def test_counter_step_zero_is_refused():
    # nimpy reports an exception raised in __init__ as a TypeError.
    with pytest.raises(TypeError, match="step must not be 0"):
        python_nim.Counter(step=0)
