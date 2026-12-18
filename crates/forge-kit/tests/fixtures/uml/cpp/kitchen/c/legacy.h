#ifndef LEGACY_H
#define LEGACY_H
#ifdef __cplusplus
extern "C" {
#endif

typedef struct node {
  int value;
  struct node* next;
} node_t;

struct ops {
  int (*open)(const char* path);
  void (*close)(int fd);
  node_t* head;
  struct node items[8];
};

enum mode { MODE_R, MODE_W = 2, MODE_RW };

int legacy_open(const char* path);
void legacy_close(node_t* n);

#ifdef __cplusplus
}
#endif
#endif
