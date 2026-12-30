// The Rust engine's C interface: native/core/src/ffi.rs.
#include <stdbool.h>

/// Starts the engine, once per process. `changed` may be called from any thread.
void firmob_open(void (*changed)(void));
/// The state as JSON. Free it with firmob_free.
char *firmob_state(void);
void firmob_free(char *text);
/// Begins an update. False when one is running or the request makes no sense.
bool firmob_start(const char *device_id, const char *plugin, const char *action, const char *serial);
/// Forgets how the last update ended. Ignored during one.
void firmob_dismiss(void);
