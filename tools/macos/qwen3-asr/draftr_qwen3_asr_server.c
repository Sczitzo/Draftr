/*
 * draftr_qwen3_asr_server.c - Persistent stdio server for Qwen3-ASR via antirez/qwen-asr
 *
 * Protocol (stdin -> stdout):
 *   Startup:
 *     On success: "READY\n" on stdout (model loaded & warmed).
 *     On failure: error diagnostic on stderr and non-zero exit.
 *
 *   Requests (stdin):
 *     "QUIT\n" -> clean shutdown, exit 0.
 *     "TRANSCRIBE <n_samples> <lang_bytes> <prompt_bytes>\n"
 *       followed immediately by:
 *         - <lang_bytes> UTF-8 bytes (e.g. "English", or empty for auto-detect)
 *         - <prompt_bytes> UTF-8 bytes (biasing system prompt, or empty)
 *         - <n_samples * 4> bytes little-endian IEEE 754 float32 mono 16 kHz PCM
 *
 *   Responses (stdout):
 *     "OK <byte_len>\n<byte_len bytes>\n"
 *     "ERR <byte_len>\n<byte_len bytes>\n"
 */

#include "qwen_asr.h"
#include "qwen_asr_kernels.h"

#include <errno.h>
#include <math.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

#define DRAFTR_MAX_SAMPLES (16000U * 600U) /* 10 minutes max per request */
#define DRAFTR_MAX_LANG_BYTES 256U
#define DRAFTR_MAX_PROMPT_BYTES 4096U

static int read_exact(FILE *fp, void *buf, size_t n) {
    uint8_t *p = (uint8_t *)buf;
    size_t got = 0;
    while (got < n) {
        size_t r = fread(p + got, 1, n - got, fp);
        if (r == 0) {
            if (ferror(fp) && errno == EINTR) {
                clearerr(fp);
                continue;
            }
            return -1;
        }
        got += r;
    }
    return 0;
}

static void write_response(const char *tag, const char *payload) {
    const char *msg = payload ? payload : "";
    size_t len = strlen(msg);
    printf("%s %zu\n", tag, len);
    if (len > 0) {
        fwrite(msg, 1, len, stdout);
    }
    fputc('\n', stdout);
    fflush(stdout);
}

static void usage(const char *prog) {
    fprintf(stderr, "Usage: %s -d <model_dir> [-t <threads>]\n", prog);
}

int main(int argc, char **argv) {
    const char *model_dir = NULL;
    int n_threads = 0;

    for (int i = 1; i < argc; i++) {
        if (strcmp(argv[i], "-d") == 0 && i + 1 < argc) {
            model_dir = argv[++i];
        } else if (strcmp(argv[i], "-t") == 0 && i + 1 < argc) {
            n_threads = atoi(argv[++i]);
        } else if (strcmp(argv[i], "-h") == 0 || strcmp(argv[i], "--help") == 0) {
            usage(argv[0]);
            return 0;
        } else {
            fprintf(stderr, "Unknown option: %s\n", argv[i]);
            usage(argv[0]);
            return 1;
        }
    }

    if (!model_dir || model_dir[0] == '\0') {
        usage(argv[0]);
        return 1;
    }

    qwen_verbose = 0;
    qwen_monitor = 0;

    if (n_threads <= 0) {
        n_threads = qwen_get_num_cpus();
    }
    if (n_threads < 1) n_threads = 1;
    if (n_threads > 32) n_threads = 32;
    qwen_set_threads(n_threads);

    qwen_ctx_t *ctx = qwen_load(model_dir);
    if (!ctx) {
        fprintf(stderr, "Failed to load Qwen3-ASR model from %s\n", model_dir);
        return 1;
    }

    /* Full-audio offline decode for single dictations (chunking is handled in Rust). */
    ctx->segment_sec = 0.0f;

    /* Signal readiness to parent Rust process. */
    printf("READY\n");
    fflush(stdout);

    char header[256];
    while (fgets(header, sizeof(header), stdin) != NULL) {
        size_t hlen = strlen(header);
        while (hlen > 0 && (header[hlen - 1] == '\n' || header[hlen - 1] == '\r')) {
            header[--hlen] = '\0';
        }
        if (hlen == 0) {
            continue;
        }
        if (strcmp(header, "QUIT") == 0) {
            break;
        }

        unsigned long n_samples = 0;
        unsigned long lang_bytes = 0;
        unsigned long prompt_bytes = 0;
        char extra = '\0';
        if (sscanf(header, "TRANSCRIBE %lu %lu %lu %c",
                   &n_samples, &lang_bytes, &prompt_bytes, &extra) != 3) {
            write_response("ERR", "malformed request header");
            break;
        }

        if (n_samples > DRAFTR_MAX_SAMPLES ||
            lang_bytes > DRAFTR_MAX_LANG_BYTES ||
            prompt_bytes > DRAFTR_MAX_PROMPT_BYTES) {
            write_response("ERR", "request exceeds size limits");
            break;
        }

        char *lang = (char *)malloc((size_t)lang_bytes + 1);
        char *prompt = (char *)malloc((size_t)prompt_bytes + 1);
        float *samples = n_samples > 0 ? (float *)malloc((size_t)n_samples * sizeof(float)) : NULL;
        if (!lang || !prompt || (n_samples > 0 && !samples)) {
            free(lang);
            free(prompt);
            free(samples);
            write_response("ERR", "out of memory");
            break;
        }

        if ((lang_bytes > 0 && read_exact(stdin, lang, (size_t)lang_bytes) != 0) ||
            (prompt_bytes > 0 && read_exact(stdin, prompt, (size_t)prompt_bytes) != 0) ||
            (n_samples > 0 && read_exact(stdin, samples, (size_t)n_samples * sizeof(float)) != 0)) {
            free(lang);
            free(prompt);
            free(samples);
            write_response("ERR", "unexpected EOF while reading payload");
            break;
        }
        lang[lang_bytes] = '\0';
        prompt[prompt_bytes] = '\0';

        if (n_samples == 0) {
            free(lang);
            free(prompt);
            free(samples);
            write_response("OK", "");
            continue;
        }

        for (unsigned long i = 0; i < n_samples; i++) {
            float v = samples[i];
            if (!isfinite(v)) {
                samples[i] = 0.0f;
            } else if (v < -1.0f) {
                samples[i] = -1.0f;
            } else if (v > 1.0f) {
                samples[i] = 1.0f;
            }
        }

        if (qwen_set_force_language(ctx, lang_bytes > 0 ? lang : NULL) != 0) {
            free(lang);
            free(prompt);
            free(samples);
            write_response("ERR", "unsupported language");
            continue;
        }

        if (qwen_set_prompt(ctx, prompt_bytes > 0 ? prompt : NULL) != 0) {
            free(lang);
            free(prompt);
            free(samples);
            write_response("ERR", "failed to set prompt");
            continue;
        }

        char *text = qwen_transcribe_audio(ctx, samples, (int)n_samples);
        free(lang);
        free(prompt);
        free(samples);

        if (!text) {
            write_response("ERR", "qwen_transcribe_audio failed");
            continue;
        }

        write_response("OK", text);
        free(text);
    }

    qwen_free(ctx);
    return 0;
}
