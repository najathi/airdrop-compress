// The Rust converter and the connection to other devices: see crates/mobile/src/lib.rs.
#include <stddef.h>
#include <stdint.h>

typedef struct {
    uint8_t *data;
    size_t length;
} DropfoldBytes;

DropfoldBytes dropfold_convert(const uint8_t *name, size_t name_length, const uint8_t *data, size_t data_length,
                               const uint8_t *settings, size_t settings_length);
DropfoldBytes dropfold_sync(const uint8_t *text, size_t length);
void dropfold_free(DropfoldBytes bytes);
