/*
 * WhatNext Windows CNG provider for SQLCipher.
 *
 * SQLCipher's bundled amalgamation (libsqlite3-sys, feature
 * bundled-sqlcipher-vendored-openssl) compiles its OpenSSL
 * crypto provider and calls a small, fixed set of OpenSSL
 * functions: AES-256-CBC with padding disabled, HMAC with
 * SHA-1/SHA-256/SHA-512, PBKDF2-HMAC, and RAND_bytes. Upstream
 * that feature builds a vendored OpenSSL from source, which
 * needs a full Perl on Windows (OpenSSL's Configure) and fails
 * the build without one. The alternatives were a vcpkg or
 * prebuilt OpenSSL install the developer maintains by hand, or
 * a downloaded prebuilt library the build script trusts.
 *
 * This file implements exactly that API surface over Windows
 * CNG (bcrypt.dll, part of Windows since Vista), the same
 * arrangement SQLCipher itself uses on Apple platforms, where
 * its provider calls CommonCrypto instead of OpenSSL. The
 * algorithms and parameters are identical to the OpenSSL
 * provider's, so database files are interchangeable with the
 * Linux and macOS builds and with Windows builds made before
 * this provider existed. No OpenSSL code is present, nothing
 * is downloaded, and the only link dependency beyond the CRT
 * is the system bcrypt library.
 *
 * The declarations live in ../include/openssl/. They declare
 * the 1.1.1 API level, so SQLCipher takes its HMAC_CTX branch
 * rather than the OpenSSL 3 EVP_MAC branch; both compute the
 * same HMAC. PRAGMA cipher_provider still answers "openssl"
 * (that string is compiled into SQLCipher's provider), while
 * PRAGMA cipher_provider_version answers with the honest
 * string OpenSSL_version returns below.
 *
 * Drop this shim when libsqlite3-sys grows a supported custom
 * or CNG provider for the bundled SQLCipher, or when the
 * store stops using SQLCipher on Windows.
 */

#ifndef _WIN32_WINNT
#define _WIN32_WINNT 0x0601
#endif
#ifndef WINVER
#define WINVER 0x0601
#endif
#define WIN32_LEAN_AND_MEAN

#include <windows.h>
#include <bcrypt.h>
#include <limits.h>
#include <stdlib.h>
#include <string.h>

#include <openssl/crypto.h>
#include <openssl/err.h>
#include <openssl/evp.h>
#include <openssl/hmac.h>
#include <openssl/objects.h>
#include <openssl/rand.h>

#if defined(_MSC_VER)
#pragma comment(lib, "bcrypt.lib")
#endif

#ifndef NT_SUCCESS
#define NT_SUCCESS(status) (((NTSTATUS)(status)) >= 0)
#endif

/* Older mingw-w64 headers miss these two flags. */
#ifndef BCRYPT_ALG_HANDLE_HMAC_FLAG
#define BCRYPT_ALG_HANDLE_HMAC_FLAG 0x00000008
#endif
#ifndef BCRYPT_USE_SYSTEM_PREFERRED_RNG
#define BCRYPT_USE_SYSTEM_PREFERRED_RNG 0x00000002
#endif

/* ------------------------------------------------------------------ */
/* Algorithm providers, opened once and shared. BCrypt provider      */
/* handles are safe to use from multiple threads; every operation    */
/* below creates its own key or hash handle from them.               */
/* ------------------------------------------------------------------ */

enum whatnext_md_id {
    WHATNEXT_MD_SHA1 = 0,
    WHATNEXT_MD_SHA256 = 1,
    WHATNEXT_MD_SHA512 = 2,
    WHATNEXT_MD_COUNT = 3
};

struct evp_md_st {
    int id;
    int size;
};

static const struct evp_md_st whatnext_sha1 = { WHATNEXT_MD_SHA1, 20 };
static const struct evp_md_st whatnext_sha256 = { WHATNEXT_MD_SHA256, 32 };
static const struct evp_md_st whatnext_sha512 = { WHATNEXT_MD_SHA512, 64 };

struct evp_cipher_st {
    int nid;
    int key_length;
    int iv_length;
    int block_size;
};

/* NID_aes_256_cbc. */
static const struct evp_cipher_st whatnext_aes_256_cbc = { 427, 32, 16, 16 };

static INIT_ONCE whatnext_providers_once = INIT_ONCE_STATIC_INIT;
static BCRYPT_ALG_HANDLE whatnext_aes_alg = NULL;
static BCRYPT_ALG_HANDLE whatnext_hmac_alg[WHATNEXT_MD_COUNT];
static DWORD whatnext_aes_key_object_length = 0;
static DWORD whatnext_hash_object_length[WHATNEXT_MD_COUNT];

static BOOL CALLBACK whatnext_open_providers(PINIT_ONCE once, PVOID param,
                                             PVOID *context)
{
    static const LPCWSTR hmac_names[WHATNEXT_MD_COUNT] = {
        BCRYPT_SHA1_ALGORITHM,
        BCRYPT_SHA256_ALGORITHM,
        BCRYPT_SHA512_ALGORITHM
    };
    NTSTATUS status;
    DWORD result_length = 0;
    int i;

    (void)once;
    (void)param;
    (void)context;

    status = BCryptOpenAlgorithmProvider(&whatnext_aes_alg,
                                         BCRYPT_AES_ALGORITHM, NULL, 0);
    if (!NT_SUCCESS(status)) {
        return FALSE;
    }
    status = BCryptSetProperty(whatnext_aes_alg, BCRYPT_CHAINING_MODE,
                               (PUCHAR)BCRYPT_CHAIN_MODE_CBC,
                               (ULONG)sizeof(BCRYPT_CHAIN_MODE_CBC), 0);
    if (!NT_SUCCESS(status)) {
        return FALSE;
    }
    status = BCryptGetProperty(whatnext_aes_alg, BCRYPT_OBJECT_LENGTH,
                               (PUCHAR)&whatnext_aes_key_object_length,
                               (ULONG)sizeof(whatnext_aes_key_object_length),
                               &result_length, 0);
    if (!NT_SUCCESS(status)) {
        return FALSE;
    }

    for (i = 0; i < WHATNEXT_MD_COUNT; i++) {
        status = BCryptOpenAlgorithmProvider(&whatnext_hmac_alg[i],
                                             hmac_names[i], NULL,
                                             BCRYPT_ALG_HANDLE_HMAC_FLAG);
        if (!NT_SUCCESS(status)) {
            return FALSE;
        }
        status = BCryptGetProperty(whatnext_hmac_alg[i],
                                   BCRYPT_OBJECT_LENGTH,
                                   (PUCHAR)&whatnext_hash_object_length[i],
                                   (ULONG)sizeof(whatnext_hash_object_length[i]),
                                   &result_length, 0);
        if (!NT_SUCCESS(status)) {
            return FALSE;
        }
    }
    return TRUE;
}

static int whatnext_providers_ready(void)
{
    return InitOnceExecuteOnce(&whatnext_providers_once,
                               whatnext_open_providers, NULL, NULL)
               ? 1
               : 0;
}

/* ------------------------------------------------------------------ */
/* Version, allocation, errors                                        */
/* ------------------------------------------------------------------ */

const char *OpenSSL_version(int type)
{
    (void)type;
    return OPENSSL_VERSION_TEXT;
}

void *OPENSSL_malloc(size_t size)
{
    return malloc(size);
}

void OPENSSL_free(void *ptr)
{
    free(ptr);
}

unsigned long ERR_get_error(void)
{
    return 0;
}

char *ERR_error_string(unsigned long error, char *buf)
{
    (void)error;
    if (buf != NULL) {
        buf[0] = '\0';
        return buf;
    }
    return (char *)"";
}

/* ------------------------------------------------------------------ */
/* Random                                                             */
/* ------------------------------------------------------------------ */

int RAND_bytes(unsigned char *buf, int num)
{
    NTSTATUS status;

    if (num < 0 || (num > 0 && buf == NULL)) {
        return 0;
    }
    if (num == 0) {
        return 1;
    }
    status = BCryptGenRandom(NULL, buf, (ULONG)num,
                             BCRYPT_USE_SYSTEM_PREFERRED_RNG);
    return NT_SUCCESS(status) ? 1 : 0;
}

void RAND_add(const void *buf, int num, double entropy)
{
    (void)buf;
    (void)num;
    (void)entropy;
}

/* ------------------------------------------------------------------ */
/* Digest and cipher descriptors                                      */
/* ------------------------------------------------------------------ */

const EVP_MD *EVP_sha1(void)
{
    return &whatnext_sha1;
}

const EVP_MD *EVP_sha256(void)
{
    return &whatnext_sha256;
}

const EVP_MD *EVP_sha512(void)
{
    return &whatnext_sha512;
}

int EVP_MD_size(const EVP_MD *md)
{
    return md != NULL ? md->size : -1;
}

const EVP_CIPHER *EVP_aes_256_cbc(void)
{
    return &whatnext_aes_256_cbc;
}

int EVP_CIPHER_nid(const EVP_CIPHER *cipher)
{
    return cipher != NULL ? cipher->nid : 0;
}

int EVP_CIPHER_key_length(const EVP_CIPHER *cipher)
{
    return cipher != NULL ? cipher->key_length : -1;
}

int EVP_CIPHER_iv_length(const EVP_CIPHER *cipher)
{
    return cipher != NULL ? cipher->iv_length : -1;
}

int EVP_CIPHER_block_size(const EVP_CIPHER *cipher)
{
    return cipher != NULL ? cipher->block_size : -1;
}

const char *OBJ_nid2sn(int nid)
{
    return nid == whatnext_aes_256_cbc.nid ? "AES-256-CBC" : "UNDEF";
}

/* ------------------------------------------------------------------ */
/* HMAC                                                               */
/* ------------------------------------------------------------------ */

struct hmac_ctx_st {
    BCRYPT_HASH_HANDLE hash;
    unsigned char *hash_object;
    DWORD hash_object_length;
    int md_size;
};

HMAC_CTX *HMAC_CTX_new(void)
{
    return (HMAC_CTX *)calloc(1, sizeof(HMAC_CTX));
}

static void whatnext_hmac_clear(HMAC_CTX *ctx)
{
    if (ctx->hash != NULL) {
        BCryptDestroyHash(ctx->hash);
        ctx->hash = NULL;
    }
    if (ctx->hash_object != NULL) {
        /* The object holds keyed state; wipe before freeing. */
        SecureZeroMemory(ctx->hash_object, ctx->hash_object_length);
        free(ctx->hash_object);
        ctx->hash_object = NULL;
        ctx->hash_object_length = 0;
    }
    ctx->md_size = 0;
}

void HMAC_CTX_free(HMAC_CTX *ctx)
{
    if (ctx == NULL) {
        return;
    }
    whatnext_hmac_clear(ctx);
    free(ctx);
}

int HMAC_Init_ex(HMAC_CTX *ctx, const void *key, int key_len,
                 const EVP_MD *md, ENGINE *engine)
{
    NTSTATUS status;

    (void)engine;
    if (ctx == NULL || md == NULL || key_len < 0 ||
        (key_len > 0 && key == NULL)) {
        return 0;
    }
    if (!whatnext_providers_ready()) {
        return 0;
    }
    whatnext_hmac_clear(ctx);
    ctx->hash_object_length = whatnext_hash_object_length[md->id];
    ctx->hash_object = (unsigned char *)malloc(ctx->hash_object_length);
    if (ctx->hash_object == NULL) {
        return 0;
    }
    status = BCryptCreateHash(whatnext_hmac_alg[md->id], &ctx->hash,
                              ctx->hash_object, ctx->hash_object_length,
                              (PUCHAR)key, (ULONG)key_len, 0);
    if (!NT_SUCCESS(status)) {
        whatnext_hmac_clear(ctx);
        return 0;
    }
    ctx->md_size = md->size;
    return 1;
}

int HMAC_Update(HMAC_CTX *ctx, const unsigned char *data, size_t len)
{
    NTSTATUS status;

    if (ctx == NULL || ctx->hash == NULL || (len > 0 && data == NULL) ||
        len > (size_t)ULONG_MAX) {
        return 0;
    }
    if (len == 0) {
        return 1;
    }
    status = BCryptHashData(ctx->hash, (PUCHAR)data, (ULONG)len, 0);
    return NT_SUCCESS(status) ? 1 : 0;
}

int HMAC_Final(HMAC_CTX *ctx, unsigned char *md, unsigned int *len)
{
    NTSTATUS status;

    if (ctx == NULL || ctx->hash == NULL || md == NULL) {
        return 0;
    }
    status = BCryptFinishHash(ctx->hash, md, (ULONG)ctx->md_size, 0);
    if (!NT_SUCCESS(status)) {
        return 0;
    }
    if (len != NULL) {
        *len = (unsigned int)ctx->md_size;
    }
    return 1;
}

/* ------------------------------------------------------------------ */
/* PBKDF2                                                             */
/* ------------------------------------------------------------------ */

int PKCS5_PBKDF2_HMAC(const char *pass, int passlen,
                      const unsigned char *salt, int saltlen, int iter,
                      const EVP_MD *digest, int keylen, unsigned char *out)
{
    NTSTATUS status;

    if (digest == NULL || out == NULL || iter <= 0 || keylen <= 0 ||
        saltlen < 0 || (saltlen > 0 && salt == NULL)) {
        return 0;
    }
    if (passlen == -1) {
        if (pass == NULL) {
            return 0;
        }
        passlen = (int)strlen(pass);
    }
    if (passlen < 0 || (passlen > 0 && pass == NULL)) {
        return 0;
    }
    if (!whatnext_providers_ready()) {
        return 0;
    }
    status = BCryptDeriveKeyPBKDF2(whatnext_hmac_alg[digest->id],
                                   (PUCHAR)pass, (ULONG)passlen,
                                   (PUCHAR)salt, (ULONG)saltlen,
                                   (ULONGLONG)iter, out, (ULONG)keylen, 0);
    return NT_SUCCESS(status) ? 1 : 0;
}

/* ------------------------------------------------------------------ */
/* AES-256-CBC, padding disabled                                      */
/*                                                                    */
/* EVP_CipherUpdate buffers its input and EVP_CipherFinal_ex runs   */
/* the whole operation, which keeps in-place buffers safe and       */
/* matches how SQLCipher drives the provider: one Update with a     */
/* full page, then Final, with the two output lengths summing to    */
/* the input length. Padding is refused rather than emulated:       */
/* SQLCipher disables it, and a caller that wants PKCS#7 padding    */
/* must fail loudly here instead of producing a database no other   */
/* provider can read.                                               */
/* ------------------------------------------------------------------ */

struct evp_cipher_ctx_st {
    int enc;
    int padding;
    int have_key;
    unsigned char key[32];
    unsigned char iv[16];
    unsigned char *buffer;
    size_t buffer_length;
    size_t buffer_capacity;
};

EVP_CIPHER_CTX *EVP_CIPHER_CTX_new(void)
{
    EVP_CIPHER_CTX *ctx =
        (EVP_CIPHER_CTX *)calloc(1, sizeof(EVP_CIPHER_CTX));
    if (ctx != NULL) {
        ctx->padding = 1;
    }
    return ctx;
}

void EVP_CIPHER_CTX_free(EVP_CIPHER_CTX *ctx)
{
    if (ctx == NULL) {
        return;
    }
    SecureZeroMemory(ctx->key, sizeof(ctx->key));
    SecureZeroMemory(ctx->iv, sizeof(ctx->iv));
    if (ctx->buffer != NULL) {
        SecureZeroMemory(ctx->buffer, ctx->buffer_capacity);
        free(ctx->buffer);
    }
    free(ctx);
}

int EVP_CIPHER_CTX_set_padding(EVP_CIPHER_CTX *ctx, int padding)
{
    if (ctx == NULL) {
        return 0;
    }
    ctx->padding = padding;
    return 1;
}

int EVP_CipherInit_ex(EVP_CIPHER_CTX *ctx, const EVP_CIPHER *cipher,
                      ENGINE *engine, const unsigned char *key,
                      const unsigned char *iv, int enc)
{
    (void)engine;
    if (ctx == NULL) {
        return 0;
    }
    if (cipher != NULL) {
        if (cipher->nid != whatnext_aes_256_cbc.nid) {
            return 0;
        }
        ctx->have_key = 0;
        SecureZeroMemory(ctx->key, sizeof(ctx->key));
        SecureZeroMemory(ctx->iv, sizeof(ctx->iv));
        if (ctx->buffer != NULL) {
            SecureZeroMemory(ctx->buffer, ctx->buffer_capacity);
        }
        ctx->buffer_length = 0;
        ctx->padding = 1;
    }
    if (enc != -1) {
        ctx->enc = enc;
    }
    if (key != NULL) {
        memcpy(ctx->key, key, sizeof(ctx->key));
        if (iv != NULL) {
            memcpy(ctx->iv, iv, sizeof(ctx->iv));
        } else {
            SecureZeroMemory(ctx->iv, sizeof(ctx->iv));
        }
        ctx->have_key = 1;
    }
    return 1;
}

int EVP_CipherUpdate(EVP_CIPHER_CTX *ctx, unsigned char *out, int *outl,
                     const unsigned char *in, int inl)
{
    (void)out;
    if (ctx == NULL || outl == NULL || inl < 0 ||
        (inl > 0 && in == NULL)) {
        return 0;
    }
    *outl = 0;
    if (inl == 0) {
        return 1;
    }
    if (ctx->buffer_length + (size_t)inl > ctx->buffer_capacity) {
        size_t capacity = ctx->buffer_capacity != 0
                              ? ctx->buffer_capacity
                              : 4096;
        unsigned char *grown;
        while (capacity < ctx->buffer_length + (size_t)inl) {
            capacity *= 2;
        }
        grown = (unsigned char *)malloc(capacity);
        if (grown == NULL) {
            return 0;
        }
        if (ctx->buffer != NULL) {
            memcpy(grown, ctx->buffer, ctx->buffer_length);
            SecureZeroMemory(ctx->buffer, ctx->buffer_capacity);
            free(ctx->buffer);
        }
        ctx->buffer = grown;
        ctx->buffer_capacity = capacity;
    }
    memcpy(ctx->buffer + ctx->buffer_length, in, (size_t)inl);
    ctx->buffer_length += (size_t)inl;
    return 1;
}

int EVP_CipherFinal_ex(EVP_CIPHER_CTX *ctx, unsigned char *out, int *outl)
{
    BCRYPT_KEY_HANDLE key_handle = NULL;
    unsigned char *key_object = NULL;
    unsigned char iv[16];
    ULONG result_length = 0;
    NTSTATUS status;
    int ok = 0;

    if (ctx == NULL || outl == NULL || !ctx->have_key) {
        return 0;
    }
    *outl = 0;
    if (ctx->padding != 0) {
        return 0;
    }
    if (ctx->buffer_length % 16 != 0 ||
        ctx->buffer_length > (size_t)ULONG_MAX ||
        ctx->buffer_length > (size_t)INT_MAX) {
        return 0;
    }
    if (ctx->buffer_length == 0) {
        return 1;
    }
    if (out == NULL || !whatnext_providers_ready()) {
        return 0;
    }

    key_object = (unsigned char *)malloc(whatnext_aes_key_object_length);
    if (key_object == NULL) {
        return 0;
    }
    status = BCryptGenerateSymmetricKey(whatnext_aes_alg, &key_handle,
                                        key_object,
                                        whatnext_aes_key_object_length,
                                        ctx->key, (ULONG)sizeof(ctx->key),
                                        0);
    if (!NT_SUCCESS(status)) {
        goto cleanup;
    }
    /* BCrypt overwrites the IV buffer with the last ciphertext
     * block; hand it a copy so the context keeps its own. */
    memcpy(iv, ctx->iv, sizeof(iv));
    if (ctx->enc) {
        status = BCryptEncrypt(key_handle, ctx->buffer,
                               (ULONG)ctx->buffer_length, NULL, iv,
                               (ULONG)sizeof(iv), out,
                               (ULONG)ctx->buffer_length, &result_length,
                               0);
    } else {
        status = BCryptDecrypt(key_handle, ctx->buffer,
                               (ULONG)ctx->buffer_length, NULL, iv,
                               (ULONG)sizeof(iv), out,
                               (ULONG)ctx->buffer_length, &result_length,
                               0);
    }
    if (!NT_SUCCESS(status) || result_length != ctx->buffer_length) {
        goto cleanup;
    }
    *outl = (int)result_length;
    ok = 1;

cleanup:
    if (key_handle != NULL) {
        BCryptDestroyKey(key_handle);
    }
    SecureZeroMemory(key_object, whatnext_aes_key_object_length);
    free(key_object);
    SecureZeroMemory(iv, sizeof(iv));
    if (ctx->buffer != NULL) {
        SecureZeroMemory(ctx->buffer, ctx->buffer_capacity);
    }
    ctx->buffer_length = 0;
    return ok;
}

/* ------------------------------------------------------------------ */
/* Link stubs for the openssl-sys Rust bindings.                      */
/*                                                                    */
/* Nothing in WhatNext calls these: SQLCipher uses only the provider */
/* surface above, and no TLS code exists in the app. But the         */
/* openssl-sys crate compiles small inline wrappers (for example     */
/* EVP_PKEY_CTX_set_dh_paramgen_generator over EVP_PKEY_CTX_ctrl,    */
/* BIO_get_mem_data over BIO_ctrl) into its rlib, and MSVC link.exe  */
/* resolves every symbol those wrappers reference even though the   */
/* wrappers themselves are never called, so the final link failed   */
/* with LNK1120 unresolved externals. These definitions satisfy the */
/* linker and fail honestly if ever reached: unsupported ctrl calls */
/* answer the way OpenSSL answers an unknown command, and lookups   */
/* return NULL, except EVP_get_digestbyname for the digests this    */
/* provider really implements.                                       */
/* ------------------------------------------------------------------ */

int EVP_PKEY_CTX_ctrl(void *ctx, int keytype, int optype, int cmd,
                      int p1, void *p2)
{
    (void)ctx;
    (void)keytype;
    (void)optype;
    (void)cmd;
    (void)p1;
    (void)p2;
    return -2;
}

long BIO_ctrl(void *bio, int cmd, long larg, void *parg)
{
    (void)bio;
    (void)cmd;
    (void)larg;
    (void)parg;
    return 0;
}

void BIO_set_flags(void *bio, int flags)
{
    (void)bio;
    (void)flags;
}

void BIO_clear_flags(void *bio, int flags)
{
    (void)bio;
    (void)flags;
}

const EVP_MD *EVP_MD_CTX_md(const void *ctx)
{
    (void)ctx;
    return NULL;
}

int EVP_PKEY_assign(void *pkey, int type, void *key)
{
    (void)pkey;
    (void)type;
    (void)key;
    return 0;
}

const EVP_MD *EVP_get_digestbyname(const char *name)
{
    if (name == NULL) {
        return NULL;
    }
    if (strcmp(name, "SHA1") == 0 || strcmp(name, "sha1") == 0) {
        return EVP_sha1();
    }
    if (strcmp(name, "SHA256") == 0 || strcmp(name, "sha256") == 0) {
        return EVP_sha256();
    }
    if (strcmp(name, "SHA512") == 0 || strcmp(name, "sha512") == 0) {
        return EVP_sha512();
    }
    return NULL;
}

int CRYPTO_get_ex_new_index(int class_index, long argl, void *argp,
                            void *new_func, void *dup_func,
                            void *free_func)
{
    (void)class_index;
    (void)argl;
    (void)argp;
    (void)new_func;
    (void)dup_func;
    (void)free_func;
    return -1;
}
