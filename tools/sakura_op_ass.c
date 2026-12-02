/* Bridges the 64-bit launcher to the translation's original 32-bit libass.
 * Protocol: "SASS" on startup, then one little-endian u32 timestamp per frame.
 * Replies: 0 to reuse the last overlay, or 1 followed by bitmap records.
 * Each record has five u32s (x, y, width, height, color), then width*height
 * bytes of tightly packed coverage. A zero width marks the end of the list.
 */
#define WIN32_LEAN_AND_MEAN
#include <windows.h>
#include <fcntl.h>
#include <io.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

typedef struct AssLibrary AssLibrary;
typedef struct AssRenderer AssRenderer;
typedef struct AssTrack AssTrack;
/* Public ASS_Image prefix from https://github.com/libass/libass/blob/master/libass/ass.h */
typedef struct AssImage {
    int w, h, stride;
    unsigned char *bitmap;
    uint32_t color;
    int dst_x, dst_y;
    struct AssImage *next;
} AssImage;

#define ASS_FUNCTIONS(X) \
    X(AssLibrary *, ass_library_init, (void)) \
    X(void, ass_library_done, (AssLibrary *)) \
    X(AssRenderer *, ass_renderer_init, (AssLibrary *)) \
    X(void, ass_renderer_done, (AssRenderer *)) \
    X(void, ass_set_frame_size, (AssRenderer *, int, int)) \
    X(void, ass_set_storage_size, (AssRenderer *, int, int)) \
    X(void, ass_set_fonts, (AssRenderer *, const char *, const char *, int, const char *, int)) \
    X(void, ass_add_font, (AssLibrary *, const char *, const char *, int)) \
    X(AssTrack *, ass_read_memory, (AssLibrary *, char *, size_t, const char *)) \
    X(void, ass_free_track, (AssTrack *)) \
    X(AssImage *, ass_render_frame, (AssRenderer *, AssTrack *, long long, int *))

#define DECLARE(result, name, args) typedef result (*name##_fn) args; static name##_fn name;
ASS_FUNCTIONS(DECLARE)
#undef DECLARE

static char *read_file(const wchar_t *path, size_t *length) {
    FILE *file = _wfopen(path, L"rb");
    if (!file) return NULL;
    char *data = NULL;
    if (fseek(file, 0, SEEK_END) == 0) {
        long size = ftell(file);
        if (size > 0 && size <= 64 * 1024 * 1024 && fseek(file, 0, SEEK_SET) == 0) {
            data = malloc((size_t)size + 1);
            if (data && fread(data, 1, (size_t)size, file) == (size_t)size) {
                data[size] = '\0';
                *length = (size_t)size;
            } else {
                free(data);
                data = NULL;
            }
        }
    }
    fclose(file);
    return data;
}

static int send_overlay(AssImage *image, int width, int height, int changed) {
    uint32_t status = changed != 0;
    if (fwrite(&status, sizeof(status), 1, stdout) != 1) return 0;
    if (!status) return fflush(stdout) == 0;
    for (; image; image = image->next) {
        if (image->w == 0 || image->h == 0) continue;
        if (image->w < 0 || image->h < 0 || image->stride < image->w || !image->bitmap ||
            image->dst_x < 0 || image->dst_y < 0 ||
            image->w > width - image->dst_x || image->h > height - image->dst_y) return 0;
        uint32_t header[5] = {
            (uint32_t)image->dst_x, (uint32_t)image->dst_y, (uint32_t)image->w,
            (uint32_t)image->h, image->color
        };
        if (fwrite(header, sizeof(header), 1, stdout) != 1) return 0;
        for (int row = 0; row < image->h; row++) {
            const unsigned char *mask = image->bitmap + (size_t)row * (size_t)image->stride;
            if (fwrite(mask, 1, (size_t)image->w, stdout) != (size_t)image->w) return 0;
        }
    }
    const uint32_t end[5] = {0};
    return fwrite(end, sizeof(end), 1, stdout) == 1 && fflush(stdout) == 0;
}

int wmain(int argc, wchar_t **argv) {
    if (argc != 9) return 1;
    int width = _wtoi(argv[1]), height = _wtoi(argv[2]);
    if (width < 1 || width > 4096 || height < 1 || height > 4096) return 1;
    if (_setmode(_fileno(stdin), _O_BINARY) < 0 ||
        _setmode(_fileno(stdout), _O_BINARY) < 0) return 1;
    setvbuf(stdout, NULL, _IOFBF, 65536);

    HMODULE dll = LoadLibraryExW(argv[3], NULL,
        LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (!dll) return 2;
#define LOAD(result, name, args) name = (name##_fn)GetProcAddress(dll, #name); if (!name) return 2;
    ASS_FUNCTIONS(LOAD)
#undef LOAD

    AssLibrary *library = ass_library_init();
    if (!library) return 3;
    AssRenderer *renderer = ass_renderer_init(library);
    if (!renderer) return 3;
    const char *font_names[] = {"AaGuiqi.ttf", "RyuminPro-Light.otf", "Yu-MinCho-Light.ttf", "HanaMinA.ttf"};
    for (int index = 0; index < 4; index++) {
        size_t length = 0;
        char *font = read_file(argv[5 + index], &length);
        if (font) {
            ass_add_font(library, font_names[index], font, (int)length);
            free(font);
        }
    }
    ass_set_storage_size(renderer, 1280, 720);
    ass_set_frame_size(renderer, width, height);
    ass_set_fonts(renderer, NULL, "MS Gothic", 1, NULL, 1);
    size_t length = 0;
    char *script = read_file(argv[4], &length);
    if (!script) return 4;
    AssTrack *track = ass_read_memory(library, script, length, NULL);
    free(script);
    if (!track) return 4;

    if (fwrite("SASS", 1, 4, stdout) != 4 || fflush(stdout) != 0) return 5;
    uint32_t timestamp;
    while (fread(&timestamp, sizeof(timestamp), 1, stdin) == 1) {
        int changed = 0;
        AssImage *images = ass_render_frame(renderer, track, timestamp, &changed);
        if (!send_overlay(images, width, height, changed)) break;
    }
    ass_free_track(track);
    ass_renderer_done(renderer);
    ass_library_done(library);
    FreeLibrary(dll);
    return 0;
}
