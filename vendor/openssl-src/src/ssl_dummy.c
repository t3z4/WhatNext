/*
 * The openssl-sys build script links libssl next to libcrypto
 * and decides static versus dynamic linking by looking for
 * both archives. SQLCipher calls no TLS function, so on
 * Windows the libssl archive holds only link stubs: the
 * openssl-sys Rust bindings compile inline wrappers over
 * these symbols into their rlib, and MSVC link.exe resolves
 * every referenced symbol even when the wrappers are never
 * called, so without these definitions the final link fails
 * with LNK1120 unresolved externals. Each stub fails honestly
 * if ever reached; there is no TLS implementation here and
 * nothing in WhatNext may mistake these for one. See shim.c
 * for the CNG provider that does the real work.
 */

#include <stdint.h>
#include <stddef.h>

int whatnext_cng_provider_ssl_dummy(void)
{
    return 0;
}

int OPENSSL_init_ssl(uint64_t opts, const void *settings)
{
    (void)opts;
    (void)settings;
    return 0;
}

long SSL_ctrl(void *ssl, int cmd, long larg, void *parg)
{
    (void)ssl;
    (void)cmd;
    (void)larg;
    (void)parg;
    return 0;
}

long SSL_CTX_ctrl(void *ctx, int cmd, long larg, void *parg)
{
    (void)ctx;
    (void)cmd;
    (void)larg;
    (void)parg;
    return 0;
}

int SSL_CTX_callback_ctrl(void *ctx, int cmd, void *fp)
{
    (void)ctx;
    (void)cmd;
    (void)fp;
    return 0;
}

int X509_LOOKUP_ctrl(void *ctx, int cmd, const char *argc, long argl,
                     char **ret)
{
    (void)ctx;
    (void)cmd;
    (void)argc;
    (void)argl;
    (void)ret;
    return 0;
}
