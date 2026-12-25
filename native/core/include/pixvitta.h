/*
 * Pixvitta core C API.
 *
 * Two rules, taken from libmpv:
 * - The core owns every buffer it hands out. Give each one back with its
 *   release call (pv_collection_release, pv_image_release, ...).
 * - The core never calls into the UI from its own threads, except for
 *   wake-up callbacks (pv_wakeup_fn).
 *
 * Paths are NUL-terminated byte strings, passed through to the file system
 * unchanged. They are not required to be UTF-8.
 *
 * Functions that can fail return PV_OK or a negative PV_ERROR_* code.
 */
#ifndef PIXVITTA_H
#define PIXVITTA_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

enum {
    PV_OK = 0,
    PV_ERROR_INVALID_ARGUMENT = -1,
    PV_ERROR_IO = -2,
    PV_ERROR_UNSUPPORTED = -3,
    PV_ERROR_DECODE = -4,
    PV_ERROR_MPV = -5,
    PV_ERROR_NOT_FOUND = -6,
    /* Only for the web, from here on, except PV_ERROR_NO_MEDIA and
     * PV_ERROR_ALREADY_THERE. */
    PV_ERROR_INVALID_LOCATION = -7,     /* not a complete address */
    PV_ERROR_UNSUPPORTED_LOCATION = -8, /* of a site the core doesn't know */
    PV_ERROR_RATE_LIMITED = -9,         /* the site asked for fewer requests */
    PV_ERROR_UNAVAILABLE = -10,         /* the site can't be reached */
    PV_ERROR_INVALID_RESPONSE = -11,
    PV_ERROR_NO_MEDIA = -12, /* there is nothing to show at the address, or in a mix */
    PV_ERROR_CANCELLED = -13,
    PV_ERROR_HALTED = -14, /* see pv_library_rate_limited and pv_library_halt */
    PV_ERROR_BUSY = -15,   /* another running copy of the app uses the web */
    /* Nobody is signed in, or the site didn't take the account: see
     * pv_library_sign_in. */
    PV_ERROR_SIGN_IN_REQUIRED = -16,
    PV_ERROR_LOCKED = -17, /* see pv_library_sign_in_from */
    PV_ERROR_ALREADY_THERE = -18, /* see pv_library_add */
};

/* What a call that doesn't wait returns while there is no answer yet. */
enum { PV_PENDING = 1 };

/* A static string. Never free it. */
const char *pv_error_string(int code);

/* Called from any thread, including the core's own, when the UI should wake
 * up and ask for what it was waiting for. It must return quickly and must not
 * call into the core: schedule the work on the UI's own thread instead. */
typedef void (*pv_wakeup_fn)(void *ctx);

/* Library ---------------------------------------------------------------- */

/* What the app remembers between runs: its settings, what each folder
 * overrides, and the recent sources. */

/* The order a folder's files are in. */
typedef enum pv_file_order {
    PV_ORDER_NAME = 0, /* natural: 2 before 10 */
    PV_ORDER_KIND = 1,
    PV_ORDER_LAST_OPENED = 2,
    PV_ORDER_DATE_ADDED = 3,
    PV_ORDER_DATE_MODIFIED = 4,
    PV_ORDER_DATE_CREATED = 5,
    PV_ORDER_SIZE = 6,
    PV_ORDER_RANDOM = 7,
} pv_file_order;

typedef enum pv_layout {
    PV_LAYOUT_CLASSIC = 0,
    PV_LAYOUT_IMMERSIVE = 1,
} pv_layout;

typedef enum pv_view_mode {
    PV_VIEW_SINGLE = 0,
    PV_VIEW_CONTINUOUS = 1,
} pv_view_mode;

typedef enum pv_media_size {
    PV_MEDIA_NATIVE_OR_SMALLER = 0, /* never scaled up */
    PV_MEDIA_FIT_WINDOW = 1,        /* scaled up to fill the view too */
} pv_media_size;

typedef struct pv_settings {
    int file_order; /* a pv_file_order */
    int layout;     /* a pv_layout */
    int media_size; /* a pv_media_size */
    int view_mode;  /* a pv_view_mode */
    bool reverse_file_order;
    bool include_hidden;
    bool wrap_navigation; /* going past either end comes back at the other */
    bool auto_hide_controls;
    bool glow_effects; /* a soft light behind highlights and the start screen */
    bool video_controls;
    bool video_autoplay;
    bool video_loop;
    bool video_muted;
    double video_volume; /* from 0 to 1 */
    int interface_zoom;  /* the interface is 1.2^(interface_zoom / 2) times its size */
} pv_settings;

typedef struct pv_library pv_library;
typedef struct pv_collection pv_collection;

/* Reads the library from the app's configuration folder, which need not
 * exist. Whatever is missing or damaged there has its default. NULL keeps
 * the library in memory only. The web cache folder is for files from the web,
 * and is emptied each time the app starts using it.
 *
 * The app keeps `web_lock_file` locked from the first web source it tries to
 * open until the library is closed and its collections and downloads are
 * released. Every copy of the app on this account must be given the same one,
 * as two would together send a site more requests than it allows. It must be
 * outside the cache, which the user may clear while the app runs: a lock on a
 * deleted file stops nobody. NULL for the web folder or the lock allows no web
 * sources.
 *
 * As long as there is no library yet, it starts with the settings, recent
 * sources and mixes of the Electron app, and what its folders remember. They
 * are saved with the first change.
 * `electron_directory` is that app's folder. Nothing in there is changed, and
 * it need not exist; NULL starts afresh.
 *
 * With PIXVITTA_TEST_WEB_PORT in the environment, requests for
 * https://host/path go to http://127.0.0.1:port/host/path instead. The app
 * then adds ".test" to the names of the web folder and the lock, and so leaves
 * alone the ones that apps on the real web use. */
pv_library *pv_library_open(const char *config_directory, const char *web_cache_directory,
                            const char *web_lock_file, const char *electron_directory);
/* Closing does not save. */
void pv_library_close(pv_library *library);
/* Writes what has changed since the last save, if anything has. Nothing else
 * writes, so call it soon after a change and before closing. */
int pv_library_save(pv_library *library);

/* The settings in effect: the app's, with what the open folder remembers on
 * top. */
void pv_library_settings(const pv_library *library, pv_settings *out);
/* Takes on the settings that differ from the ones in effect. File order,
 * layout, media size and view mode are also remembered by the open folder.
 * Changing how files are listed doesn't change the open collection: call
 * pv_library_reload. */
int pv_library_change_settings(pv_library *library, const pv_settings *settings);

/* Loads the media files at the top level of a folder, in the order that
 * folder remembers. The path may also be a file: its folder is loaded, with
 * the file selected. A hidden file brings in the folder's other hidden files,
 * which stay through reloads until include_hidden is turned on and off again.
 * An address starting with https:// loads what is there instead: a thread or a
 * gallery. It waits for the disk or the site, so call it from a worker thread.
 * It changes nothing in the library, and its result can be dropped; pass it to
 * pv_library_show to open it. PV_ERROR_NOT_FOUND if there is no such thing,
 * PV_ERROR_UNSUPPORTED for a file that is not an image or a video. */
int pv_library_load(const pv_library *library, const char *location, pv_collection **out);
/* Loads the open collection again, with the settings now in effect. The item
 * at `index` stays selected, or the one that takes its place if it is
 * gone. A source of a mix that fails keeps the items it had, with its error,
 * unless no other has any. With `only_folders`, for when only the settings
 * changed, a mix keeps what it has from the web, and no site is asked. */
int pv_library_reload(const pv_library *library, const pv_collection *collection, size_t index,
                      bool only_folders, pv_collection **out);
/* Loads another source, and gives the open collection with it at the end. The
 * item at `index` stays selected. PV_ERROR_ALREADY_THERE if it has the source
 * already. As slow as pv_library_load. */
int pv_library_add(const pv_library *library, const pv_collection *collection, size_t index,
                   const char *location, pv_collection **out);
/* Loads a mix from the recent ones. A source that fails is there without
 * items. */
int pv_library_load_mix(const pv_library *library, uint64_t mix, pv_collection **out);
/* Makes a loaded collection the open one. A folder's settings take effect. A
 * source that was opened or added becomes the most recent, and a mix is saved
 * as it is now. The library doesn't keep the pointer. */
void pv_library_show(pv_library *library, const pv_collection *collection);

/* Called when pv_library_rate_limited or the downloads change. NULL removes
 * it. */
void pv_library_set_wakeup_callback(pv_library *library, pv_wakeup_fn callback, void *ctx);
/* Whether a site refused a request for coming too soon. No request is sent
 * any more until the app restarts: tell the user, and quit. */
bool pv_library_rate_limited(const pv_library *library);
/* Ends every request, now and later. Loads that are waiting for a site
 * return, and a download that is being written is finished. Call it before
 * quitting. */
void pv_library_halt(pv_library *library);

/* ExHentai is only for people with an account at the E-Hentai forums. Signing
 * in takes the values of two cookies the forums set, `ipb_member_id` and
 * `ipb_pass_hash`. PV_ERROR_INVALID_ARGUMENT if they can't be that. The site
 * isn't asked: an account it doesn't take fails with
 * PV_ERROR_SIGN_IN_REQUIRED when a gallery is opened. The account is stored in
 * the configuration folder at once, in a file only the user can read. What
 * was opened with an earlier account gets nothing more. */
bool pv_library_signed_in(const pv_library *library);
int pv_library_sign_in(pv_library *library, const char *member_id, const char *pass_hash);
/* Forgets the account on this computer. */
void pv_library_sign_out(pv_library *library);

#ifdef __linux__
/* The browsers that have been used on this computer, to sign in with the
 * account of one instead. */
typedef struct pv_browsers pv_browsers;

pv_browsers *pv_browsers_find(void);
size_t pv_browsers_count(const pv_browsers *browsers);
/* NULL out of range. */
const char *pv_browsers_name(const pv_browsers *browsers, size_t index);
/* Reads the two cookies from the browser's files, and nothing else.
 * PV_ERROR_NOT_FOUND if nobody is signed in to the forums there, and
 * PV_ERROR_IO if the files can't be read. PV_ERROR_LOCKED if the cookies are
 * encrypted with a password from the desktop's keyring that isn't among
 * `passwords`: get the ones the browsers keep there, and call again. */
int pv_library_sign_in_from(pv_library *library, const pv_browsers *browsers, size_t index,
                            const char *const *passwords, size_t password_count);
void pv_browsers_release(pv_browsers *browsers);
#endif

/* A source or a mix opened before. */
typedef struct pv_recent {
    const char *title;    /* what to call it, in UTF-8 */
    const char *location; /* a folder's path, or an address. NULL for a mix */
    bool web;             /* it is an address */
    uint64_t mix;         /* for pv_library_load_mix. 0 for a source */
    size_t source_count;
    const char *sources;  /* what a mix's sources are called, in UTF-8 */
    bool pinned;          /* only a mix can be */
} pv_recent;

/* Pinned mixes first, then the rest, newest first. */
size_t pv_library_recent_count(const pv_library *library);
/* The strings are valid until the list changes. PV_ERROR_NOT_FOUND out of
 * range. */
int pv_library_recent(const pv_library *library, size_t index, pv_recent *out);
void pv_library_forget_recent(pv_library *library, size_t index);
/* A pinned mix stays in the list, and can have a name. An empty name goes back
 * to one made from its sources'. */
void pv_library_pin_mix(pv_library *library, uint64_t mix, bool pinned);
void pv_library_rename_mix(pv_library *library, uint64_t mix, const char *name);

/* Collections ------------------------------------------------------------ */

typedef enum pv_media_kind {
    PV_MEDIA_IMAGE = 1,
    PV_MEDIA_VIDEO = 2,
} pv_media_kind;

/* A pv_collection is a snapshot of the media items of one source, or of
 * several in a mix, which take turns. It does not follow changes there.
 * All calls are safe from any thread. Strings belong to the collection, and
 * are NULL out of range. */

/* Where it is from: the folder's absolute path, or the address of its page.
 * NULL for a mix of more than one source. */
const char *pv_collection_location(const pv_collection *collection);
/* What to call it, in UTF-8. */
const char *pv_collection_title(const pv_collection *collection);
/* The site it is from and how much is there, such as "nhentai · 20 pages".
 * NULL for a folder and for a mix of more than one source. */
const char *pv_collection_origin(const pv_collection *collection);
/* Whether it has files from a folder, which the order in the settings is
 * for. */
bool pv_collection_can_sort(const pv_collection *collection);
size_t pv_collection_count(const pv_collection *collection);
/* The item to show first. 0 in an empty collection. */
size_t pv_collection_selected(const pv_collection *collection);
/* Names an item while the app runs, also after a reload. An item whose file
 * has changed has another ID. 0 out of range. */
uint64_t pv_collection_id(const pv_collection *collection, size_t index);
/* The index of the item with an ID, or -1. */
ptrdiff_t pv_collection_find(const pv_collection *collection, uint64_t id);
/* Where an item of a collection loaded earlier is in this one, also if its
 * file has changed since. -1 if it isn't there. */
ptrdiff_t pv_collection_find_same(const pv_collection *collection, const pv_collection *before, size_t index);
/* What to call an item, in UTF-8. */
const char *pv_collection_name(const pv_collection *collection, size_t index);
/* Where an item's file is. NULL for one from the web: see pv_fetch. */
const char *pv_collection_path(const pv_collection *collection, size_t index);
/* A pv_media_kind, or 0 out of range. The first call for an item may
 * read its file's header. Unambiguous content takes precedence over the
 * extension. Call when about to show an item. */
int pv_collection_kind(const pv_collection *collection, size_t index);
/* The kind as far as it is known without reading the file. For lists. */
int pv_collection_listed_kind(const pv_collection *collection, size_t index);
/* Says which item is on screen. A source on the web fetches it first, and
 * then what is around it. Call it for a new collection too, before
 * pv_library_show. An index past the end says that none is any more, and only
 * what a pv_fetch wants still comes. */
void pv_collection_select(const pv_collection *collection, size_t index);
/* The same for a collection that takes the place of another, or of none if
 * that is NULL. Sources they share go on with what they fetch, and the others
 * stop. */
void pv_collection_replace(const pv_collection *collection, const pv_collection *before, size_t index);
void pv_collection_release(pv_collection *collection);

/* A source of a collection. */
typedef struct pv_source {
    const char *title;    /* in UTF-8 */
    const char *location; /* a folder's path, or an address */
    bool web;             /* it is an address */
    const char *origin;   /* as pv_collection_origin. NULL until it has loaded once */
    size_t count;         /* of its items */
    int error;            /* why it couldn't be loaded the last time, or PV_OK */
} pv_source;

/* 1 for a collection that isn't a mix. */
size_t pv_collection_source_count(const pv_collection *collection);
/* The strings belong to the collection. PV_ERROR_NOT_FOUND out of range. */
int pv_collection_source(const pv_collection *collection, size_t source, pv_source *out);
/* The source an item is from. */
size_t pv_collection_source_of(const pv_collection *collection, size_t index);
/* The mix it is among the recent ones, from when it gets a second source. 0 if
 * it isn't one. */
uint64_t pv_collection_mix(const pv_collection *collection);
/* The collection without one of its sources, to pass to pv_library_show. The
 * item at `index` stays selected, or the nearest one that is left. Loads
 * nothing. NULL if it has no other source. */
pv_collection *pv_collection_without(const pv_collection *collection, size_t source, size_t index);

/* Downloads -------------------------------------------------------------- */

/* Items from the web can be saved on the user's disk. That goes on when their
 * collection is released, but not when the library is closed. */

/* Saves an item in a folder, which need not exist. If its name is taken, the
 * file gets a number. An item that is on its way already isn't saved twice.
 * False if it isn't from the web. */
bool pv_library_download(pv_library *library, const pv_collection *collection, size_t index,
                         const char *directory);
/* Whether every item is from the web, of sites that are fine with fetching
 * all there is. */
bool pv_collection_can_download_all(const pv_collection *collection);
/* Saves every item, one after another, in a folder inside `directory` called
 * what the collection is. False if the collection can't be, or another one is
 * still being saved. */
bool pv_library_download_all(pv_library *library, const pv_collection *collection,
                             const char *directory);
/* Whether a whole collection is being saved. */
bool pv_library_downloading_all(const pv_library *library);

typedef enum pv_download_state {
    PV_DOWNLOAD_QUEUED = 1,
    PV_DOWNLOAD_ACTIVE = 2,
    PV_DOWNLOAD_COMPLETE = 3,
    PV_DOWNLOAD_FAILED = 4,
} pv_download_state;

/* The downloads as they are now, oldest first. One that ended goes from the
 * list after a moment, just long enough to show how it went. */
typedef struct pv_downloads pv_downloads;

pv_downloads *pv_library_downloads(const pv_library *library);
/* What is being saved, in the same order, for the names and thumbnails. An
 * item can be there twice: pv_collection_find gives the newest. It belongs to
 * the downloads. */
const pv_collection *pv_downloads_items(const pv_downloads *downloads);
/* Names a download while the app runs. 0 out of range. */
uint64_t pv_downloads_id(const pv_downloads *downloads, size_t index);
/* A pv_download_state, or 0 out of range. */
int pv_downloads_state(const pv_downloads *downloads, size_t index);
void pv_downloads_release(pv_downloads *downloads);

/* Item files ------------------------------------------------------------- */

/* Wants an item's file until it is released. The file of an item in a folder
 * is there at once. One from the web comes when the site's limits allow; if
 * nobody wants it any more by then, it isn't requested. */
typedef struct pv_fetch pv_fetch;

typedef enum pv_part {
    PV_PART_MEDIA = 0,
    PV_PART_THUMBNAIL = 1, /* for pv_thumbnailer_load only */
    PV_PART_LINK = 2,      /* the item's address on the web, not a file */
    PV_PART_COPY = 3,      /* the item's file for another app, sooner than
                            * what is only fetched ahead */
} pv_part;

/* `done` is called once, when pv_fetch_status is no longer PV_PENDING, unless
 * it wasn't to begin with. Not after pv_fetch_release returns. NULL out of
 * range, and for the link of an item in a folder. */
pv_fetch *pv_fetch_start(const pv_collection *collection, size_t index, int part,
                         pv_wakeup_fn done, void *ctx);
/* PV_PENDING, PV_OK or an error. */
int pv_fetch_status(const pv_fetch *fetch);
/* The file or the address, once the status is PV_OK. Valid until
 * pv_fetch_release. */
const char *pv_fetch_path(const pv_fetch *fetch);
/* The file under the item's own name, to give to other apps, once a
 * PV_PART_COPY fetch is PV_OK. For an item from the web the path is good
 * until this is asked for another one, or the app starts again. NULL if there
 * is none. */
const char *pv_fetch_named_path(const pv_fetch *fetch);
void pv_fetch_release(pv_fetch *fetch);

/* Images ----------------------------------------------------------------- */

/* Decoded pixels: 8-bit RGBA, sRGB, straight (not premultiplied) alpha, top
 * row first, with EXIF orientation already applied. Read-only. */
typedef struct pv_image {
    uint32_t width;
    uint32_t height;
    uint32_t stride; /* bytes per row */
    const uint8_t *pixels;
} pv_image;

/* Decodes a still image (the first frame of an animated one). Safe to call
 * from any thread. */
int pv_image_decode(const char *path, pv_image **out);
/* Decodes the first frame of a video, turned upright. It starts a decoder of
 * its own, so it takes longer than an image. Safe to call from any thread, but
 * libmpv needs LC_NUMERIC set to "C". */
int pv_video_first_frame(const char *path, pv_image **out);
/* Frees the pixels. Call it from any thread once the UI is done with them. */
void pv_image_release(pv_image *image);

/* Thumbnails ------------------------------------------------------------- */

typedef struct pv_thumbnailer pv_thumbnailer;

typedef struct pv_thumbnail {
    pv_image *image;                      /* release it with pv_image_release */
    uint32_t source_width, source_height; /* of the image or video itself */
} pv_thumbnail;

/* Keeps thumbnails in the given folder, which need not exist, within a size
 * limit. NULL keeps none. */
pv_thumbnailer *pv_thumbnailer_create(const char *cache_directory);
void pv_thumbnailer_release(pv_thumbnailer *thumbnailer);
/* A small picture of the item a finished PV_PART_THUMBNAIL fetch is for: from
 * the cache or made now for a file in a folder, and the site's own for an
 * item from the web, which is not kept. A file that has changed gets a new
 * one. With `only_cached` it never makes one: PV_ERROR_NOT_FOUND if there is
 * none yet. Safe to call from several threads at once. */
int pv_thumbnailer_load(const pv_thumbnailer *thumbnailer, const pv_fetch *fetch, bool only_cached,
                        pv_thumbnail *out);

/* Animations ------------------------------------------------------------- */

/* Plays an image frame by frame. Animated GIF, WebP and PNG files and HEIF
 * sequences (animated AVIF) have their frames; any other image is a still
 * with a single frame. Frames are decoded one at a time as they are asked
 * for, so an animation's memory doesn't grow with its length. */
typedef struct pv_animation pv_animation;

/* Opens any image the core can decode. Safe to call from any thread. */
int pv_animation_open(const char *path, pv_animation **out);
/* Decodes the next frame, as a whole composited picture in the same pixel
 * format as pv_image_decode. After the last frame it starts again from the
 * first, forever; the file's own loop count is ignored. *duration_ms is how
 * long to show the frame; it is 0 when the file has a single frame (a still
 * image), which means there is nothing more to ask for. A duration of 10 ms
 * or less in the file is reported as 100 ms, as browsers do. Release each
 * frame with pv_image_release; frames may outlive the animation. One thread
 * at a time per animation. If the decoder panics, this and every later call
 * on the animation return PV_ERROR_DECODE; it can still be released. */
int pv_animation_next_frame(pv_animation *animation, pv_image **out, uint32_t *duration_ms);
/* Call it from any thread, but not while a pv_animation_next_frame call on
 * the same animation is running. */
void pv_animation_release(pv_animation *animation);

/* View ------------------------------------------------------------------- */

/* Pure calculations, so every UI lays things out the same way. Sizes are in
 * whatever unit the caller uses; nothing is rounded or snapped. */

typedef struct pv_size {
    double width, height;
} pv_size;

typedef struct pv_rect {
    double x, y, width, height;
} pv_rect;

/* How far content is zoomed and panned in a view. `scale` multiplies the
 * fitted size, from 1 to 10; `pan_x` and `pan_y` move the content's centre
 * away from the view's. Start from {1, 0, 0}, keep one per item shown, and
 * change it only through the calls below, which keep it within its
 * limits. */
typedef struct pv_zoom {
    double scale, pan_x, pan_y;
} pv_zoom;

/* The area content is shown in. */
typedef struct pv_view {
    double width, height;
    int media_size; /* a pv_media_size */
} pv_view;

/* Where content of the given size is drawn in a view: scaled down to fit with
 * its aspect ratio kept, scaled up only with PV_MEDIA_FIT_WINDOW, and
 * centred. If any size is zero, negative, NaN or infinite, the result is an
 * empty rect at the origin, and the zoom calls below return {1, 0, 0}. */
pv_rect pv_view_fit(pv_size content, pv_view view);

/* Where content is drawn at the given zoom: the fit, scaled around the
 * view's centre and moved by the pan. */
pv_rect pv_view_zoomed(pv_size content, pv_view view, pv_zoom zoom);

/* Multiplies the zoom by `factor`, kept between 1 and 10, so that the
 * content under the point (x, y) of the view stays there, as far as the pan
 * limits allow. Zoom by wheel or pinch around the pointer. A factor that is
 * not finite and positive, or a point that is not finite, only keeps the
 * zoom within its limits. */
pv_zoom pv_view_zoom_by(pv_size content, pv_view view, pv_zoom zoom, double factor, double x,
                        double y);

/* Moves the content by (dx, dy), stopping where its edge would come inside
 * the view's; content narrower or shorter than the view stays centred that
 * way. Call it with (0, 0) when the view or the content changes size, to
 * bring the pan back within the new limits. */
pv_zoom pv_view_pan_by(pv_size content, pv_view view, pv_zoom zoom, double dx, double dy);

/* Zooms in by `steps` keyboard steps (out if negative) around the view's
 * centre. */
pv_zoom pv_view_step_zoom(pv_size content, pv_view view, pv_zoom zoom, int steps);

/* The zoom factors for pv_view_zoom_by and pv_scroll_zoom_column from a wheel
 * turn of `notches` (Qt's angle delta divided by 120) and from a touchpad
 * scroll of `pixels`, positive to zoom in. Fractions count, so a turn zooms
 * the same however the device splits it into events. */
double pv_view_wheel_zoom_factor(double notches);
double pv_view_touchpad_zoom_factor(double pixels);

/* Continuous scroll ------------------------------------------------------ */

/* Lays a collection's items out in one column, one under another, for a view
 * that scrolls through them. An item's height is a guess until its size is
 * known, from the collection or by being set, so setting one moves the items
 * below it: pv_scroll_hold and pv_scroll_held keep what is on screen in place.
 * One thread at a time. */
typedef struct pv_scroll pv_scroll;

/* Doesn't keep the collection. NULL makes an empty one. */
pv_scroll *pv_scroll_create(const pv_collection *collection);
void pv_scroll_release(pv_scroll *scroll);
/* `column` is how much of the width the column takes, from 0.3 to 1. */
void pv_scroll_set_view(pv_scroll *scroll, double width, double column, int media_size);
/* An item's own size, once known. */
void pv_scroll_set_item_size(pv_scroll *scroll, size_t index, pv_size size);
/* Of the whole column. */
double pv_scroll_height(const pv_scroll *scroll);
/* Where an item is, from the top of the column. */
pv_rect pv_scroll_item(const pv_scroll *scroll, size_t index);
/* The item at a height, or the nearest one. */
size_t pv_scroll_item_at(const pv_scroll *scroll, double y);
/* What stays where it is on screen when the layout changes: a line of an item,
 * `part` of the way down it and `offset` below the top of the view. */
typedef struct pv_scroll_place {
    size_t index;
    double part;
    double offset;
} pv_scroll_place;
/* The place to hold in a view of that height, scrolled to `y`, before the
 * layout changes. It is in the current item, if any of it shows, so that stays
 * on screen. */
pv_scroll_place pv_scroll_hold(const pv_scroll *scroll, double y, double height, size_t current);
/* Where to scroll to after that. It can be past either end. */
double pv_scroll_held(const pv_scroll *scroll, pv_scroll_place place);
/* The column made wider by `steps` keyboard steps (narrower if negative). */
double pv_scroll_step_column(double column, int steps);
/* The column made `factor` times wider, such as by a wheel or touchpad zoom
 * factor. */
double pv_scroll_zoom_column(double column, double factor);

/* Video ------------------------------------------------------------------ */

typedef struct pv_player pv_player;
typedef struct pv_video_renderer pv_video_renderer;

/* libmpv needs LC_NUMERIC set to "C"; set it before creating a player. */
int pv_player_create(pv_player **out);
/* Stops playback. No wake-up callback runs once this returns. A renderer
 * created from the player stays valid until pv_video_renderer_destroy. */
void pv_player_destroy(pv_player *player);

/* Called when a new video frame is ready to draw, or playback has moved.
 * Redraw and call pv_player_playback. Setting a callback also calls it once.
 * NULL removes it. */
void pv_player_set_wakeup_callback(pv_player *player, pv_wakeup_fn callback, void *ctx);

/* Loads a file from its beginning, playing or paused on its first frame.
 * Create the player's renderer first: libmpv drops the video track of a file loaded
 * while it has none, and plays its sound only. */
int pv_player_load(pv_player *player, const char *path, bool paused);
int pv_player_stop(pv_player *player);
/* Unpausing a video that ended plays it again from the beginning. */
int pv_player_set_paused(pv_player *player, bool paused);
/* Whether videos start again at their end, which they do unless told not to.
 * One that doesn't pauses on its last frame. Stays as set when another file
 * loads. */
int pv_player_set_looping(pv_player *player, bool looping);

typedef struct pv_playback {
    /* In seconds. Both are 0 until a loaded file starts playing, and duration
     * also while it isn't known. */
    double position, duration;
    /* The size the video is meant to be shown at. 0 until it starts. */
    uint32_t width, height;
    bool paused;
    bool ended;  /* paused at its end */
    bool failed; /* the file can't be played */
    /* It has sound, muted or not. False until it starts. */
    bool has_sound;
} pv_playback;

/* The state as of the last wake-up. */
int pv_player_playback(pv_player *player, pv_playback *out);

/* Move playback to a position, or by a number of seconds (back if negative),
 * exactly rather than to a keyframe. Moving before the start goes to the
 * start; moving past the end starts again from the beginning when looping, or
 * shows the last frame while paused. They return before the player has moved, and do
 * nothing while no file is loaded. pv_player_playback gives the position of
 * a pv_player_seek at once. A drag can send one for every movement. */
int pv_player_seek(pv_player *player, double position);
int pv_player_seek_by(pv_player *player, double seconds);

/* The volume goes from 0 to 1 and starts at 1; equal steps sound about equal.
 * Volume and mute are the player's, not the file's: they stay as set when
 * another file loads. */
int pv_player_set_volume(pv_player *player, double volume);
int pv_player_set_muted(pv_player *player, bool muted);

/* Video is drawn with OpenGL into the UI's own framebuffer. The three
 * renderer calls must run on the UI's render thread with its OpenGL context
 * current. */
typedef void *(*pv_get_proc_address_fn)(void *ctx, const char *name);
int pv_video_renderer_create(pv_player *player, pv_get_proc_address_fn get_proc_address,
                             void *get_proc_address_ctx, pv_video_renderer **out);
/* Draws the current frame into framebuffer `fbo` (0 for the default one) at
 * width x height pixels, filling it: give it the shape of the video. */
int pv_video_renderer_render(pv_video_renderer *renderer, int fbo, int width, int height,
                             bool flip_y);
void pv_video_renderer_destroy(pv_video_renderer *renderer);

#ifdef __cplusplus
}
#endif

#endif
