#include "ggml-backend.h"
#include "llama.h"
#include <stdio.h>
#include <stdlib.h>

enum { DONE, NO_GRAPHICS, NOT_LOADED, NO_CONTEXT, NOT_DECIDED };

struct engine {
    struct llama_model * model;
    struct llama_context * context;
    const struct llama_vocab * vocabulary;
    uint32_t size;
    int32_t tokens;
};

static void quiet(enum ggml_log_level level, const char * text, void * data) {
    (void) level;
    (void) text;
    (void) data;
}

int engine_open(int descriptor, struct engine ** opened) {
    llama_log_set(quiet, NULL);
    llama_backend_init();
    ggml_backend_dev_t graphics = ggml_backend_dev_by_type(GGML_BACKEND_DEVICE_TYPE_GPU);
    if (graphics == NULL) graphics = ggml_backend_dev_by_type(GGML_BACKEND_DEVICE_TYPE_IGPU);
    if (graphics == NULL) return NO_GRAPHICS;
    FILE * file = fdopen(descriptor, "rb");
    struct engine * engine = calloc(1, sizeof(struct engine));
    if (file == NULL || engine == NULL) return NOT_LOADED;
    ggml_backend_dev_t devices[] = { graphics, NULL };
    struct llama_model_params options = llama_model_default_params();
    options.devices = devices;
    options.n_gpu_layers = -1;
    options.check_tensors = true;
    engine->model = llama_model_load_from_file_ptr(file, options);
    if (engine->model == NULL) return NOT_LOADED;
    engine->vocabulary = llama_model_get_vocab(engine->model);
    engine->tokens = llama_vocab_n_tokens(engine->vocabulary);
    *opened = engine;
    return DONE;
}

int32_t engine_tokens(const struct engine * engine, const char * text, int32_t length, bool special, int32_t * tokens, int32_t room) {
    return llama_tokenize(engine->vocabulary, text, length, tokens, room, false, special);
}

static bool fits(struct engine * engine, uint32_t size) {
    if (engine->context != NULL && engine->size >= size) return true;
    if (engine->context != NULL) llama_free(engine->context);
    struct llama_context_params options = llama_context_default_params();
    options.n_ctx = size;
    options.n_batch = size;
    options.n_ubatch = size;
    options.n_seq_max = 1;
    options.n_outputs_max = 1;
    options.no_perf = true;
    engine->context = llama_init_from_model(engine->model, options);
    engine->size = engine->context == NULL ? 0 : size;
    return engine->context != NULL;
}

static bool processed(struct llama_context * context, const int32_t * tokens, int32_t count) {
    struct llama_batch_ext * batch = llama_batch_ext_init(context);
    bool done = batch != NULL && count > 0;
    for (int32_t at = 0; done && at < count; at++) {
        done = llama_batch_ext_add_token(batch, 0, tokens[at]) == at && llama_batch_ext_set_pos(batch, at, &at);
    }
    done = done && llama_batch_ext_set_output_logits(batch, count - 1, true);
    done = done && llama_process(context, LLAMA_PROCESS_TYPE_DECODE, batch) == 0;
    if (batch != NULL) llama_batch_ext_free(batch);
    return done;
}

int engine_decide(struct engine * engine, uint32_t size, const int32_t * tokens, int32_t count, const int32_t * labels, int32_t options, float * scores) {
    for (int32_t at = 0; at < options; at++) {
        if (labels[at] < 0 || labels[at] >= engine->tokens) return NOT_DECIDED;
    }
    if (!fits(engine, size)) return NO_CONTEXT;
    llama_memory_clear(llama_get_memory(engine->context), true);
    if (!processed(engine->context, tokens, count)) return NOT_DECIDED;
    const float * all = llama_get_logits_ith(engine->context, -1);
    if (all == NULL) return NOT_DECIDED;
    for (int32_t at = 0; at < options; at++) scores[at] = all[labels[at]];
    return DONE;
}
