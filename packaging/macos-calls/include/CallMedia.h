#ifndef FEDERRA_CALL_MEDIA_H
#define FEDERRA_CALL_MEDIA_H
#include <stdint.h>
#include <stddef.h>
#ifdef __cplusplus
extern "C" {
#endif

/* Returns zero on success. No Room, network, device access or credentials. */
int32_t federra_calls_self_test(void);

/* Copies both buffers before returning. 0 stop, 1 connect, 2 publish,
 * 3 focus, 4 mute, 5 unmute, 6 remove participant, 7 roster (event 12),
 * 8 stop sharing, 9 minimize after chat opens, 256 + key index installs raw key bytes.
 * Events 13/14 indicate local sharing started/stopped, 15 requests chat.
 * Events 16/17 indicate remote video appeared/disappeared. */
void federra_call_command(uint64_t id, int32_t command, const void *data, size_t length,
                          const void *secret, size_t size, void (*notify)(uint64_t, int32_t));

#ifdef __cplusplus
}
#endif
#endif
