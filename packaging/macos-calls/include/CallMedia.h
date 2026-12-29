#ifndef FEDERRA_CALL_MEDIA_H
#define FEDERRA_CALL_MEDIA_H
#include <stdint.h>
#ifdef __cplusplus
extern "C" {
#endif

/* Returns zero on success. No Room, network, device access or credentials. */
int32_t federra_calls_self_test(void);

#ifdef __cplusplus
}
#endif
#endif
