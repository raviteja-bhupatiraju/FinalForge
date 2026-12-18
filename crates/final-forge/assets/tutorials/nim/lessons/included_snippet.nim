## A file that lesson 19 pulls in with `include`: its text is pasted into
## the including module, so it shares that module's scope. It is not meant
## to be compiled on its own.

proc fromInclude(): string = "defined in included_snippet.nim"
