/*
 * WhatNext Windows CNG provider (see opensslv.h). The
 * openssl-sys build script includes this header to learn the
 * OPENSSL_NO_* configuration of the library it links. The shim
 * implements only the surface declared in the sibling headers
 * and has no optional algorithms to switch off, so there is
 * deliberately nothing to define here.
 */
#ifndef WHATNEXT_SHIM_OPENSSLCONF_H
#define WHATNEXT_SHIM_OPENSSLCONF_H

#endif
