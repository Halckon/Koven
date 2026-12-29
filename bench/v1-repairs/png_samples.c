// Independent oracle. Ask the pinned libpng for deinterlaced samples without
// changing channel layout, bit depth, gamma, byte order, or palette indices.
#include <png.h>
#include <setjmp.h>
#include <stdio.h>
#include <stdlib.h>

int main(int argc, char **argv) {
    if (argc != 2) return 2;
    FILE *in = fopen(argv[1], "rb");
    if (!in) return 2;
    png_structp png = png_create_read_struct(PNG_LIBPNG_VER_STRING, NULL, NULL, NULL);
    if (!png) return 2;
    png_infop info = png_create_info_struct(png);
    if (!info) return 2;
    if (setjmp(png_jmpbuf(png))) {
        png_destroy_read_struct(&png, &info, NULL);
        fclose(in);
        return 1;
    }
    png_init_io(png, in);
    png_read_png(png, info, PNG_TRANSFORM_IDENTITY, NULL);
    const png_uint_32 height = png_get_image_height(png, info);
    const png_size_t stride = png_get_rowbytes(png, info);
    png_bytepp rows = png_get_rows(png, info);
    // PNG leaves unused low bits in sub-byte rows unspecified.
    const unsigned used = (png_get_image_width(png, info)
        * png_get_bit_depth(png, info) * png_get_channels(png, info)) % 8;
    for (png_uint_32 y = 0; y < height; y++) {
        if (used) rows[y][stride - 1] &= (png_byte)(0xffu << (8 - used));
        if (fwrite(rows[y], 1, stride, stdout) != stride) return 2;
    }
    png_destroy_read_struct(&png, &info, NULL);
    fclose(in);
    return fflush(stdout) == 0 ? 0 : 2;
}
