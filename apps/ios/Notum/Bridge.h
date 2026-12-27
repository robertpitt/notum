#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

// Synchronous. The receiver copies PDF or UTF-8 diagnostic bytes before returning.
// Source is borrowed for this call and may be null only when length is zero.
typedef void (*NotumReceiver)(void * _Nonnull context, bool success,
                              const uint8_t * _Nonnull bytes, size_t length);
void notum_preview(const uint8_t * _Nullable source, size_t length,
                   void * _Nonnull context, NotumReceiver _Nonnull receive);

// UIKit ranges in UTF-16 code units. RGB is packed as 0xRRGGBB.
typedef struct {
    uint32_t location, length, rgb;
    bool bold, italic;
} NotumHighlight;

// As with preview, the array is borrowed only for the synchronous callback.
typedef void (*NotumHighlights)(void * _Nonnull context,
                               const NotumHighlight * _Nonnull spans, size_t count);
void notum_highlight(const uint8_t * _Nullable source, size_t length,
                     void * _Nonnull context, NotumHighlights _Nonnull receive);
