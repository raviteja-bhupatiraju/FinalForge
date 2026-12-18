/* ccl_ml.h - shared by the OCaml stubs (the hand-written ones and the generated per-class ones). */
#ifndef CCL_ML_H
#define CCL_ML_H
#include <stdint.h>
/* Raises Ccl.App.Error (status, ccl_last_error ()). */
void ccl_ml_fail(int32_t status);
#endif
