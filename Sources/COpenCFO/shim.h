#pragma once
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct CfoStore CfoStore;
typedef struct {
    uint8_t *bytes;
    size_t len;
    bool failed;
} CfoReply;

// Inputs are borrowed synchronously; every reply must be freed exactly once.
CfoReply cfo_open(const uint8_t *path, size_t len, CfoStore **out);
CfoReply cfo_call(const CfoStore *store, const uint8_t *request, size_t len,
                  const uint8_t *pdf, size_t pdf_len);
// The callback runs synchronously on the caller's thread. Copy the UTF-8
// status before returning. Neither the callback nor its context is retained.
typedef void (*CfoProgress)(const void *context, const uint8_t *bytes, size_t len);
CfoReply cfo_chat(const CfoStore *store, const uint8_t *request, size_t len,
                  CfoProgress progress, const void *context);
void cfo_free(CfoReply reply);
void cfo_close(CfoStore *store);
