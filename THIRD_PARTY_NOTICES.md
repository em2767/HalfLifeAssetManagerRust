# Third-Party Notices

Half-Life Asset Manager (Rust + Rune rewrite) is a derivative work of
[Half-Life Asset Manager](https://github.com/SamVanheer/HalfLifeAssetManager).
See `LICENSE.md` for the project license.

## Original project credits

The following libraries and components were used by the original Half-Life Asset Manager,
listed here in no particular order. Thanks go out to the developers and contributors behind
each of these libraries who generously donated their work to other free projects.

* [Half-Life SDK](https://github.com/ValveSoftware/halflife) - Half-Life 1 SDK, Copyright Valve Corp.
  Original model viewer code and model file format definitions.
  **Note:** this is not a permissive license. See the
  [Half-Life SDK license](https://github.com/ValveSoftware/halflife/blob/master/LICENSE).
* [fmtlib](https://github.com/fmtlib/fmt) - Copyright (c) 2012 - present, Victor Zverovich,
  distributed under the MIT license. String formatting in log messages.
* [spdlog](https://github.com/gabime/spdlog) - Copyright (c) 2016 Gabi Melman, distributed
  under the MIT license. Used for message logging.
* [OpenGL Mathematics (glm)](https://github.com/g-truc/glm) - Copyright (c) 2005 - G-Truc
  Creation, distributed under the MIT license. Vector mathematics and interaction with OpenGL APIs.
* [OpenAL Soft](https://github.com/kcat/openal-soft) - Copyright (c) 2015, Archontis Politis;
  Copyright (c) 2019, Anis A. Hireche; Copyright (c) 2019, Christopher Robinson; distributed
  under the BSD 3-Clause license. Used for audio playback.
* [libnyquist](https://github.com/ddiakopoulos/libnyquist) - Copyright (c) 2019, Dimitri
  Diakopoulos, distributed under the BSD 2-Clause "Simplified" License. Used for audio file
  decoding. Dependencies included by libnyquist can be found
  [here](https://github.com/ddiakopoulos/libnyquist/blob/master/COPYING).
* [Qt](https://www.qt.io/) - Copyright 2023 The Qt Company Ltd, distributed under the GNU
  Lesser General Public License (LGPL) version 2.1 (see `licenses/Qt/LGPL3`). Used for the user
  interface and configuration files of the original application.

### Original contributors

* [Joël Troch](https://github.com/JoelTroch)
* [Nico](https://github.com/incognico)
* [Marc-Antoine Lortie](https://github.com/malortie)

## Rust + Rune rewrite

The rewrite is built with Rust crates and the Rune toolkit; each dependency keeps its own
license. Principal components:

* [Rune](https://github.com/anomalyco/rune) - MIT License, Copyright (c) 2026 Anomaly
  (UI, GPU facade and packaging CLI, pinned by Git revision in `Cargo.toml`).
* `wgpu` and the Rust crate ecosystem used by the application and its dependencies (see
  `Cargo.lock` for the exact versions and their licenses).
