# A Python extension is a shared library, not a program.
switch("app", "lib")
# nimpy needs real thread-local storage (it is emulated on some targets).
switch("tlsEmulation", "off")
