## A second helper module for lesson 19 (modules).

import std/strutils

proc shout*(s: string): string = s.toUpperAscii & "!"
proc whisper*(s: string): string = s.toLowerAscii & "..."
proc frame*(s: string): string = "[" & s & "]"
