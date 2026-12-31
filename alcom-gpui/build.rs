/*
 * Copyright (c) 2026 anatawa12 and other contributors
 * SPDX-License-Identifier: MPL-2.0
 *
 * This Source Code Form is subject to the terms of the Mozilla Public
 * License, v. 2.0. If a copy of the MPL was not distributed with this
 * file, You can obtain one at http://mozilla.org.
 */

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    #[cfg(windows)]
    {
        println!("cargo:rerun-if-changed=packaging/icon.rc");
        println!("cargo:rerun-if-changed=../vrc-get-gui/icons/icon.ico");
        embed_resource::compile("packaging/icon.rc", embed_resource::NONE)
            .manifest_required()
            .unwrap();
    }
}
