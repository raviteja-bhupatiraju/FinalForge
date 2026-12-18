# Package

version       = "1.0.0"
author        = "Final Forge"
description   = "Nim Tour: a lesson-by-lesson introduction to Nim for programmers who know another language"
license       = "MIT"
srcDir        = "lessons"
binDir        = "bin"
bin           = @[
  "lesson01_hello",
  "lesson02_variables",
  "lesson03_basic_types",
  "lesson04_control_flow",
  "lesson05_procs",
  "lesson06_ordinals",
  "lesson07_arrays_seqs",
  "lesson08_strings",
  "lesson09_tuples_objects",
  "lesson10_iterators_closures",
  "lesson11_generics",
  "lesson12_object_variants",
  "lesson13_oop",
  "lesson14_exceptions",
  "lesson15_effects",
  "lesson16_memory",
  "lesson17_templates",
  "lesson18_macros",
  "lesson19_modules",
  "lesson20_operators_converters",
  "lesson21_pragmas_ffi",
  "lesson22_async",
  "lesson23_threads",
  "lesson24_testing",
  "lesson25_capstone",
]

# Dependencies

requires "nim >= 2.2.0"

# Tasks

import std/[strutils, algorithm, os]

task test, "Compile and run every lesson (examples and tests; exercises stay skipped)":
  ## `nimble test` (and the Final Forge Test Explorer) runs this. Each
  ## lesson prints its walkthrough and then its unittest results; the task
  ## stops with an error if any lesson fails to build or has a failing test.
  ## To check one lesson WITH its exercises, use Check Lesson (Ctrl+Alt+K)
  ## or `nim c -r -d:tryExercises lessons/<lesson>.nim`.
  var lessons: seq[string]
  for f in listFiles("lessons"):
    let name = f.extractFilename
    if name.startsWith("lesson") and name.endsWith(".nim"):
      lessons.add f
  lessons.sort()
  for f in lessons:
    echo "=== ", f
    exec "nim c -r --hints:off --outdir:bin " & f
