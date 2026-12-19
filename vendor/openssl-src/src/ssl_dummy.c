/*
 * The openssl-sys build script links libssl next to libcrypto
 * and decides static versus dynamic linking by looking for
 * both archives. SQLCipher calls no TLS function, so on
 * Windows the libssl archive is this one inert object: present
 * so the link line the vendored path emits resolves, empty of
 * any symbol a caller could mistake for a TLS implementation.
 * See shim.c for the provider that does the real work.
 */

int whatnext_cng_provider_ssl_dummy(void)
{
    return 0;
}
