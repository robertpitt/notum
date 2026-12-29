#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

// Synchronous. The receiver copies result or UTF-8 diagnostic bytes before returning.
// Source is borrowed for this call and may be null only when length is zero.
typedef void (*NotumReceiver)(void * _Nonnull context, bool success,
                              const uint8_t * _Nonnull bytes, size_t length);
typedef struct {
    const char * _Nonnull title;
    const char * _Nonnull condition;
    const uint8_t * _Nullable rgb;
    size_t rgb_length;
    const uint8_t * _Nullable cmyk;
    size_t cmyk_length;
    double bleed_mm;
    const char * _Nullable approved; // Exact reviewed UTF-8 JSON for requested output.
} NotumPrintSettings;

// folder is null for individual files, otherwise a borrowed, NUL-terminated
// UTF-8 directory path under an active Files project grant.
// filename selects the grammar. target is pdf, html, project, svg, png, review, requested,
// latex:<template> or ua1/a2u/proof with non-null print settings. All pointers
// are borrowed for this call. Image pages are one-based.
void notum_compile(const uint8_t * _Nullable source, size_t length,
                   const char * _Nullable folder, const char * _Nonnull filename,
                   const char * _Nonnull target, size_t page,
                   const NotumPrintSettings * _Nullable settings,
                   void * _Nonnull context, NotumReceiver _Nonnull receive);

// Read an archive under a Files grant. Return the root filename only after
// validation, a successful in-memory build and extraction to private staging.
void notum_import_project(const char * _Nonnull path, const char * _Nonnull staging,
                          void * _Nonnull context, NotumReceiver _Nonnull receive);

// Borrow three immutable project snapshots for this synchronous call.
// Choice 0 returns a conflict byte and UTF-8 summary. 1 requires no
// conflicts. 2 or 3 explicitly selects local or incoming conflict versions.
typedef struct {
    const uint8_t * _Nullable data;
    size_t length;
} NotumArchive;
void notum_compare(NotumArchive base, NotumArchive local, NotumArchive incoming,
                   uint8_t choice, void * _Nonnull context, NotumReceiver _Nonnull receive);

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

// Logical points inside SwiftUI's keyboard and system safe area.
// mode indexes the shared Write, Split, Read switch.
typedef struct {
    float source_width, source_height, sidebar_width;
    float bar_height, status_height, header_padding, footer_padding;
    bool horizontal, sidebar, sheet;
    bool open, new_document, documents, modes, export_pdf, save;
    bool editing, reading, formatting, tools, page_count, fit;
} NotumLayout;

NotumLayout notum_layout(float width, float height, float text_scale, float modes_width,
                         uint8_t mode, float split_ratio, bool documents_open);
