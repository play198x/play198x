#ifndef PLAY198X_H
#define PLAY198X_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

/// One open tune. Every function takes a live pointer from p198_tune_open.
typedef struct P198Tune P198Tune;

typedef struct {
    uint32_t channels;
    uint32_t patterns;
    /// Entries in the order table that the song plays.
    uint32_t orders;
    uint32_t sample_slots;
    /// One pass through the song.
    uint64_t duration_ms;
    bool loops;
} P198TuneInfo;

typedef struct {
    uint32_t order;
    uint32_t pattern;
    uint32_t row;
} P198Position;

typedef enum {
    P198_TEXT_TITLE = 0,
    P198_TEXT_FORMAT_TAG = 1,
    /// Add the sample slot, counting from zero.
    P198_TEXT_SAMPLE = 2,
} P198Text;

/// Opens a copy of `bytes`, paused. On failure returns NULL and writes a
/// NUL-terminated UTF-8 message to `error`, cut short if it does not fit.
P198Tune *_Nullable p198_tune_open(const uint8_t *_Nullable bytes, size_t len,
                                   const char *_Nonnull name, uint32_t sample_rate,
                                   char *_Nonnull error, size_t error_capacity);

/// Frees the tune. No other call may be running or follow.
void p198_tune_free(P198Tune *_Nullable tune);

P198TuneInfo p198_tune_info(const P198Tune *_Nonnull tune);

/// Copies UTF-8 text without a NUL and returns its full length. Call with a
/// capacity of zero to measure it.
size_t p198_tune_text(const P198Tune *_Nonnull tune, uint32_t field,
                      uint8_t *_Nullable out, size_t capacity);

/// Safe from any thread.
void p198_tune_set_playing(const P198Tune *_Nonnull tune, bool playing);

/// Safe from any thread.
P198Position p198_tune_position(const P198Tune *_Nonnull tune);

/// Fills `frames` interleaved stereo frames, with silence when paused.
/// Never locks or allocates. Only one thread may render a tune at a time.
void p198_tune_render(const P198Tune *_Nonnull tune, float *_Nonnull out, size_t frames);

#endif
