#ifndef KIT_EXPORT_H
#define KIT_EXPORT_H

#ifdef _WIN32
#define KIT_EXPORT __declspec(dllexport)
#else
#define KIT_EXPORT __attribute__((visibility("default")))
#endif

#define Q_OBJECT
#define SIGNALS public
#define EXPORT KIT_EXPORT

#endif  // KIT_EXPORT_H
