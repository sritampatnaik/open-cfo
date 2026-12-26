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
void cfo_free(CfoReply reply);
void cfo_close(CfoStore *store);
