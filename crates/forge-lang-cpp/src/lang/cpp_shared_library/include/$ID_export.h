/* Export macros of the $NAME shared library.
 *
 *   $UPPER_API       marks a function that is part of the library's interface:
 *                    Windows: dllexport while the library is built ($UPPER_BUILDING is defined), dllimport
 *                             for programs that use it;
 *                    GCC/Clang: visibility("default") (the library is built with -fvisibility=hidden);
 *   $UPPER_NOEXCEPT  `noexcept` in C++ (an exception must not leave the library), nothing in C.
 *
 * Define $UPPER_STATIC when the library is built or used as a static library.
 */
#ifndef $ID_EXPORT_H
#define $ID_EXPORT_H

#if defined($UPPER_STATIC)
#define $UPPER_API
#elif defined(_WIN32) || defined(__CYGWIN__)
#ifdef $UPPER_BUILDING
#define $UPPER_API __declspec(dllexport)
#else
#define $UPPER_API __declspec(dllimport)
#endif
#elif defined(__GNUC__)
#define $UPPER_API __attribute__((visibility("default")))
#else
#define $UPPER_API
#endif

#ifdef __cplusplus
#define $UPPER_NOEXCEPT noexcept
#else
#define $UPPER_NOEXCEPT
#endif

#endif /* $ID_EXPORT_H */
