#include "whisper.h"

#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <string>
#include <vector>

namespace {

constexpr uint32_t kFrameMagic = 0x44525731; // "DRW1"
constexpr uint32_t kMaxVocabBytes = 4096;
constexpr uint32_t kMaxSamples = 16000 * 120;

void log_to_stderr(enum ggml_log_level /*level*/, const char * text, void * /*user_data*/) {
    if (text != nullptr) {
        std::fputs(text, stderr);
    }
}

bool read_exact(void * dst, size_t bytes) {
    if (bytes == 0) {
        return true;
    }
    uint8_t * ptr = static_cast<uint8_t *>(dst);
    size_t read_total = 0;
    while (read_total < bytes) {
        size_t n = std::fread(ptr + read_total, 1, bytes - read_total, stdin);
        if (n == 0) {
            return false;
        }
        read_total += n;
    }
    return true;
}

bool read_u32_le(uint32_t & out) {
    uint8_t b[4] = {};
    if (!read_exact(b, 4)) {
        return false;
    }
    out = static_cast<uint32_t>(b[0])
        | (static_cast<uint32_t>(b[1]) << 8)
        | (static_cast<uint32_t>(b[2]) << 16)
        | (static_cast<uint32_t>(b[3]) << 24);
    return true;
}

bool write_u32_le(uint32_t v) {
    uint8_t b[4] = {
        static_cast<uint8_t>(v & 0xFF),
        static_cast<uint8_t>((v >> 8) & 0xFF),
        static_cast<uint8_t>((v >> 16) & 0xFF),
        static_cast<uint8_t>((v >> 24) & 0xFF),
    };
    return std::fwrite(b, 1, 4, stdout) == 4;
}

bool write_reply(uint32_t status, const std::string & msg) {
    uint32_t len = static_cast<uint32_t>(msg.size());
    if (!write_u32_le(status) || !write_u32_le(len)) {
        return false;
    }
    if (len > 0 && std::fwrite(msg.data(), 1, len, stdout) != len) {
        return false;
    }
    std::fflush(stdout);
    return true;
}

std::string trim_ascii(const std::string & s) {
    size_t start = 0;
    while (start < s.size() && (s[start] == ' ' || s[start] == '\t' || s[start] == '\r' || s[start] == '\n')) {
        ++start;
    }
    size_t end = s.size();
    while (end > start && (s[end - 1] == ' ' || s[end - 1] == '\t' || s[end - 1] == '\r' || s[end - 1] == '\n')) {
        --end;
    }
    return s.substr(start, end - start);
}

} // namespace

int main(int argc, char ** argv) {
    std::string model_path;
    std::string lang = "auto";
    int threads = 4;

    for (int i = 1; i < argc; ++i) {
        if (std::strcmp(argv[i], "--model") == 0 && i + 1 < argc) {
            model_path = argv[++i];
        } else if (std::strcmp(argv[i], "--threads") == 0 && i + 1 < argc) {
            threads = std::atoi(argv[++i]);
        } else if (std::strcmp(argv[i], "--lang") == 0 && i + 1 < argc) {
            lang = argv[++i];
        }
    }

    if (threads < 1) threads = 1;
    if (threads > 32) threads = 32;
    if (model_path.empty()) {
        std::fprintf(stdout, "ERR missing --model argument\n");
        std::fflush(stdout);
        return 1;
    }

    whisper_log_set(log_to_stderr, nullptr);

    whisper_context_params cparams = whisper_context_default_params();
    cparams.use_gpu = true;
    cparams.flash_attn = true;
    whisper_context * ctx = whisper_init_from_file_with_params(model_path.c_str(), cparams);
    if (ctx == nullptr) {
        cparams.use_gpu = false;
        cparams.flash_attn = false;
        ctx = whisper_init_from_file_with_params(model_path.c_str(), cparams);
    }
    if (ctx == nullptr) {
        std::fprintf(stdout, "ERR failed to load whisper model\n");
        std::fflush(stdout);
        return 1;
    }

    std::fprintf(stdout, "READY\n");
    std::fflush(stdout);

    for (;;) {
        uint32_t magic = 0;
        if (!read_u32_le(magic)) {
            break;
        }
        if (magic != kFrameMagic) {
            write_reply(1, "invalid frame magic");
            break;
        }
        uint32_t vocab_len = 0;
        if (!read_u32_le(vocab_len) || vocab_len > kMaxVocabBytes) {
            write_reply(1, "invalid vocab frame length");
            break;
        }
        std::string vocab(vocab_len, '\0');
        if (vocab_len > 0 && !read_exact(&vocab[0], vocab_len)) {
            break;
        }
        uint32_t sample_count = 0;
        if (!read_u32_le(sample_count)) {
            break;
        }
        if (sample_count == 0) {
            break;
        }
        if (sample_count > kMaxSamples) {
            write_reply(1, "audio chunk exceeded max sample count");
            break;
        }
        std::vector<float> samples(sample_count);
        if (!read_exact(samples.data(), static_cast<size_t>(sample_count) * sizeof(float))) {
            break;
        }
        for (float & s : samples) {
            if (!std::isfinite(s)) {
                s = 0.0f;
            }
        }

        whisper_full_params wparams = whisper_full_default_params(WHISPER_SAMPLING_GREEDY);
        wparams.n_threads = threads;
        wparams.no_context = true;
        wparams.no_timestamps = true;
        wparams.single_segment = false;
        wparams.print_special = false;
        wparams.print_progress = false;
        wparams.print_realtime = false;
        wparams.print_timestamps = false;
        wparams.language = lang.c_str();
        wparams.initial_prompt = vocab.empty() ? nullptr : vocab.c_str();

        if (whisper_full(ctx, wparams, samples.data(), static_cast<int>(samples.size())) != 0) {
            if (!write_reply(1, "whisper_full transcription failed")) {
                break;
            }
            continue;
        }

        std::string combined;
        const int n_seg = whisper_full_n_segments(ctx);
        for (int i = 0; i < n_seg; ++i) {
            const char * seg = whisper_full_get_segment_text(ctx, i);
            if (seg == nullptr) {
                continue;
            }
            std::string piece = trim_ascii(seg);
            if (piece.empty()) {
                continue;
            }
            if (!combined.empty()) {
                combined.push_back(' ');
            }
            combined += piece;
        }

        if (!write_reply(0, combined)) {
            break;
        }
    }

    whisper_free(ctx);
    return 0;
}
