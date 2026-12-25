//
// Copyright 2021 The ANGLE Project Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.
//

#ifndef COMPILER_TRANSLATOR_VALIDATETYPESIZELIMITATIONS_H_
#define COMPILER_TRANSLATOR_VALIDATETYPESIZELIMITATIONS_H_

#include "compiler/translator/IntermNode.h"

namespace sh
{

class TDiagnostics;

// Returns true if the given shader does not violate certain
// implementation-defined limits on the size of variables' types.
// |maxUniformVectors| is for the uniforms outside of blocks, all together. 0 means no limit.
bool ValidateTypeSizeLimitations(const ShBuiltInResources &limits,
                                 TIntermNode *root,
                                 TSymbolTable *symbolTable,
                                 TDiagnostics *diagnostics,
                                 unsigned int maxUniformVectors);

}  // namespace sh

#endif  // COMPILER_TRANSLATOR_VALIDATETYPESIZELIMITATIONS_H_
