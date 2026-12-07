#ifndef DOPAMINE_RENEW_H
#define DOPAMINE_RENEW_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

typedef void (*ds_event_cb)(void *ctx, const char *json_event);
typedef int32_t (*ds_prompt_cb)(void *ctx, const char *json_question, char *out_buf, size_t out_cap);

/// Initialize rustls crypto provider and async runtime. Safe to call multiple times.
void ds_init(void);

/// Execute a JSON request for `op` synchronously on the calling background thread.
/// Returns a newly allocated UTF-8 JSON string that MUST be freed with `ds_free`.
char *ds_call(const char *op,
              const char *json_req,
              ds_event_cb event_cb,
              ds_prompt_cb prompt_cb,
              void *ctx);

/// Cooperatively cancel an in-flight operation registered under `op_id`.
void ds_cancel(const char *op_id);

/// Free a string returned by `ds_call`.
void ds_free(char *ptr);

#ifdef __cplusplus
}
#endif

#endif /* DOPAMINE_RENEW_H */
