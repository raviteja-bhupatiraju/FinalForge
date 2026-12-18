/* Nim: the entry of libapp.so on Android.  libccl.so (the activity) calls ccl_app_main(), which runs the program: the
   main module is compiled with --app:lib --noMain:on, so its top-level code runs inside NimMain, called here once. */
extern void NimMain(void);
int ccl_app_main(void) {
    NimMain();
    return 0;
}
