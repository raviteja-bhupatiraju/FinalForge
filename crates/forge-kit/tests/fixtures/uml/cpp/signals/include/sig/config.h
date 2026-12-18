#pragma once
#if defined(_WIN32)
#  ifdef SIG_BUILD
#    define SIG_API __declspec(dllexport)
#  else
#    define SIG_API __declspec(dllimport)
#  endif
#else
#  define SIG_API __attribute__((visibility("default")))
#endif
#define SIG_DISABLE_COPY(Class) Class(const Class&) = delete; Class& operator=(const Class&) = delete;
