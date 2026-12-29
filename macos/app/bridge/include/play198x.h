#ifndef PLAY198X_H
#define PLAY198X_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

/// One open tune, picture, animation or archive. Every function takes a live pointer from p198_open.
typedef struct P198Tune P198Tune;
/// Only one thread at a time may use a picture or an animation.
typedef struct P198Picture P198Picture;
typedef struct P198Animation P198Animation;
/// An archive or disk image with several files in it.
typedef struct P198Archive P198Archive;

/// What a file turned out to be: one is set, or neither if it did not open.
typedef struct {
    P198Tune *_Nullable tune;
    P198Picture *_Nullable picture;
    P198Animation *_Nullable animation;
    P198Archive *_Nullable archive;
} P198File;

typedef struct {
    /// Never freed. NULL when the file isn't recognised.
    const char *_Nullable name;
    /// Whether p198_archive_open is worth trying.
    bool opens;
    bool is_archive;
} P198Kind;

typedef enum {
    P198_MOTION_NONE = 0,
    /// Cells of a Spectrum screen swap ink and paper.
    P198_MOTION_FLASH = 1,
    /// Ranges of an Amiga picture's palette rotate.
    P198_MOTION_CYCLE = 2,
} P198Motion;

typedef struct {
    /// Never freed.
    const char *_Nonnull format;
    /// The file has no signature, so `format` is a guess from its size.
    bool probable;
    uint32_t width;
    uint32_t height;
    /// The shape of one pixel: 2 by 1 is twice as wide as it is tall.
    uint32_t pixel_width;
    uint32_t pixel_height;
    /// Opaque RGBA rows, `width * height * 4` bytes, until the picture is
    /// ticked, restarted or freed.
    const uint8_t *_Nonnull pixels;
    uint32_t colours;
    /// Red, green and blue bytes, `colours * 3`, until the picture is freed.
    const uint8_t *_Nonnull palette;
    P198Motion motion;
    /// How many ranges of colours cycle.
    uint32_t ranges;
} P198PictureInfo;

typedef struct {
    uint32_t frames;
    /// The one on show, counting from 0.
    uint32_t frame;
    /// Goes false by itself after the last frame, unless looping.
    bool playing;
    /// False when the file leaves its speed to whoever plays it.
    bool speed_set;
    /// Frames a second, or 0 when the file times each frame.
    uint32_t rate;
} P198AnimationState;

typedef enum {
    P198_KIND_MODULE = 0,
    /// Four channels: the AY chip's three, then the Spectrum's speaker.
    P198_KIND_AY = 1,
    P198_KIND_SID = 2,
    /// Five channels: two pulses, the triangle, noise and samples.
    P198_KIND_NSF = 3,
    /// Three channels.
    P198_KIND_YM = 4,
    /// Four channels: two pulses, the wave channel and noise.
    P198_KIND_GBS = 5,
    /// Four channels, and perhaps a fifth for the computer's own speaker. Or
    /// eight for two sound chips: the left one's first.
    P198_KIND_SAP = 6,
    /// Eight channels, which play recorded sounds, so they have no notes.
    P198_KIND_SPC = 7,
} P198TuneKind;

typedef struct {
    P198TuneKind kind;
    /// How many songs the file holds, and which this is, counting from zero.
    uint32_t songs;
    uint32_t song;
    uint32_t channels;
    /// Zero in a chip tune, as are the next two.
    uint32_t patterns;
    /// Entries in the order table that the song plays.
    uint32_t orders;
    uint32_t sample_slots;
    /// One pass through the song, or zero when the file does not say.
    uint64_t duration_ms;
    bool loops;
} P198TuneInfo;

typedef struct {
    uint32_t order;
    uint32_t pattern;
    uint32_t row;
    /// Time into the song, back to the loop each time round.
    uint64_t time_ms;
    /// The sample and note each channel is sounding. Both count from 1, with
    /// zero for a quiet channel; notes run from C-1 to B-3. A chip tune has no
    /// samples, and its notes are MIDI's, with A-4 at 69.
    uint8_t samples[8];
    uint8_t notes[8];
} P198Position;

/// One channel's entry in one row. The note and sample are zero when empty.
typedef struct {
    uint8_t note;
    uint8_t sample;
    uint8_t effect;
    uint8_t param;
} P198Cell;

typedef enum {
    P198_TEXT_TITLE = 0,
    P198_TEXT_FORMAT = 1,
    P198_TEXT_AUTHOR = 2,
    /// Whatever else the file says: often who published it and when.
    P198_TEXT_COMMENT = 3,
    /// Add the sample slot, counting from zero.
    P198_TEXT_SAMPLE = 0x1000,
    /// Add the song, counting from zero.
    P198_TEXT_SONG = 0x2000,
} P198Text;

/// Opens a copy of `bytes`, with a tune paused. On failure returns neither and
/// writes a NUL-terminated UTF-8 message to `error`, cut short if it does not fit.
P198File p198_open(const uint8_t *_Nullable bytes, size_t len, const char *_Nonnull name,
                   uint32_t sample_rate, char *_Nonnull error, size_t error_capacity);

/// The archive calls are safe from any thread. Files count from zero.
size_t p198_archive_count(const P198Archive *_Nonnull archive);

/// Copies the file's path inside the archive, as p198_tune_text does.
size_t p198_archive_path(const P198Archive *_Nonnull archive, size_t index,
                         uint8_t *_Nullable out, size_t capacity);

/// Reads the file to see what it is, without decoding it.
P198Kind p198_archive_kind(const P198Archive *_Nonnull archive, size_t index);

/// Opens one file, as p198_open does. It may be another archive.
P198File p198_archive_open(const P198Archive *_Nonnull archive, size_t index,
                           uint32_t sample_rate, char *_Nonnull error, size_t error_capacity);

void p198_archive_free(P198Archive *_Nullable archive);

P198PictureInfo p198_picture_info(const P198Picture *_Nonnull picture);

/// Lets time pass in a picture that moves, and returns whether it changed.
bool p198_picture_tick(P198Picture *_Nonnull picture, uint64_t elapsed_ns);

/// Goes back to how it looked when opened, and returns whether it changed.
bool p198_picture_restart(P198Picture *_Nonnull picture);

void p198_picture_free(P198Picture *_Nullable picture);

/// The frame on show. Its pixels and palette last until the next tick, show or free.
P198PictureInfo p198_animation_frame(const P198Animation *_Nonnull animation);

P198AnimationState p198_animation_state(const P198Animation *_Nonnull animation);

/// `jiffies` holds every frame for that many sixtieths of a second; 0 keeps
/// the file's own timing.
void p198_animation_play(P198Animation *_Nonnull animation, bool playing, bool looping,
                         uint32_t jiffies);

/// Lets time pass, and returns whether the frame changed.
bool p198_animation_tick(P198Animation *_Nonnull animation, uint64_t elapsed_ns);

/// Goes to a frame, and returns whether it could.
bool p198_animation_show(P198Animation *_Nonnull animation, uint32_t frame);

void p198_animation_free(P198Animation *_Nullable animation);

/// Frees the tune. No other call may be running or follow.
void p198_tune_free(P198Tune *_Nullable tune);

/// Opens another song from the same file, or the same one from its start. It
/// is a new tune, paused. On failure returns NULL and writes to `error`.
P198Tune *_Nullable p198_tune_song(const P198Tune *_Nonnull tune, uint32_t song,
                                   char *_Nonnull error, size_t error_capacity);

typedef enum {
    P198_STATUS_GOING = 0,
    /// The song reached its end, and is silent from here.
    P198_STATUS_FINISHED = 1,
    /// The tune's own program went wrong, and it is silent from here.
    P198_STATUS_FAILED = 2,
} P198Status;

/// Safe from any thread.
P198Status p198_tune_status(const P198Tune *_Nonnull tune);

P198TuneInfo p198_tune_info(const P198Tune *_Nonnull tune);

/// Copies UTF-8 text without a NUL and returns its full length. Call with a
/// capacity of zero to measure it.
size_t p198_tune_text(const P198Tune *_Nonnull tune, uint32_t field,
                      uint8_t *_Nullable out, size_t capacity);

/// Safe from any thread.
void p198_tune_set_playing(const P198Tune *_Nonnull tune, bool playing);

/// Safe from any thread.
///
/// `delay` is how many frames the speaker is behind p198_tune_render, so this
/// is what is being heard. After a seek it is where the seek went.
P198Position p198_tune_position(const P198Tune *_Nonnull tune, uint64_t delay);

/// The last `count` frames heard from one channel, muted or not, oldest first.
void p198_tune_wave(const P198Tune *_Nonnull tune, uint64_t delay, uint32_t channel,
                    int8_t *_Nonnull out, size_t count);

/// Goes to a time in a module, as if it had played to there, or in a YM tune.
/// The next render takes it up. Does nothing to any other chip tune.
void p198_tune_seek(const P198Tune *_Nonnull tune, uint64_t time_ms);

/// One bit for each channel left out, channel 1 lowest.
void p198_tune_set_muted(const P198Tune *_Nonnull tune, uint32_t channels);

/// Reads the song itself, wherever it is playing.
P198Cell p198_tune_cell(const P198Tune *_Nonnull tune, uint32_t pattern, uint32_t row,
                        uint32_t channel);

/// Fills `frames` interleaved stereo frames, with silence when paused.
/// Never waits or allocates. Only one thread may render a tune at a time.
void p198_tune_render(const P198Tune *_Nonnull tune, float *_Nonnull out, size_t frames);

#endif
