//
// Copyright 2021 The ANGLE Project Authors. All rights reserved.
// Use of this source code is governed by a BSD-style license that can be
// found in the LICENSE file.
//

#include "compiler/translator/ValidateTypeSizeLimitations.h"

#include <limits>
#include <unordered_map>

#include <anglebase/numerics/safe_math.h>

#include "angle_gl.h"
#include "common/utilities.h"
#include "compiler/translator/Diagnostics.h"
#include "compiler/translator/Symbol.h"
#include "compiler/translator/SymbolTable.h"
#include "compiler/translator/VariablePacker.h"
#include "compiler/translator/blocklayout.h"
#include "compiler/translator/tree_util/IntermTraverse.h"
#include "compiler/translator/util.h"

namespace sh
{

namespace
{

using CheckedSize = angle::base::CheckedNumeric<size_t>;

struct TypeSize
{
    // In the std140 layout, counted in components.
    CheckedSize components = 0;
    size_t alignment       = 1;
    // By the packing rules of the GLSL ES 1.00.17 spec, Appendix A, section 7.
    CheckedSize packedComponents = 0;
};

// Traverses intermediate tree to ensure that the shader does not
// exceed certain implementation-defined limits on the sizes of types.
class ValidateTypeSizeLimitationsTraverser : public TIntermTraverser
{
  public:
    ValidateTypeSizeLimitationsTraverser(const ShBuiltInResources &limits,
                                         TSymbolTable *symbolTable,
                                         TDiagnostics *diagnostics,
                                         unsigned int maxUniformVectors)
        : TIntermTraverser(true, false, false, symbolTable),
          mLimits(limits),
          mDiagnostics(diagnostics),
          mMaxUniformVectors(maxUniformVectors),
          mTotalPrivateVariablesSize(0)
    {
        ASSERT(diagnostics);
    }

    bool visitDeclaration(Visit visit, TIntermDeclaration *node) override
    {
        const TIntermSequence &sequence = *(node->getSequence());

        for (TIntermNode *variableNode : sequence)
        {
            // See CollectVariablesTraverser::visitDeclaration for a
            // deeper analysis of the AST structures that might be
            // encountered.
            TIntermSymbol *asSymbol = variableNode->getAsSymbolNode();
            TIntermBinary *asBinary = variableNode->getAsBinaryNode();

            if (asBinary != nullptr)
            {
                ASSERT(asBinary->getOp() == EOpInitialize);
                asSymbol = asBinary->getLeft()->getAsSymbolNode();
            }

            ASSERT(asSymbol);

            const TVariable &variable = asSymbol->variable();
            if (variable.symbolType() == SymbolType::AngleInternal)
            {
                // Ignore internal variables.
                continue;
            }

            const TType &variableType = asSymbol->getType();

            // Compute the std140 layout of this variable, assuming
            // it's a member of a block (which it might not be).
            const TypeSize typeSize = getTypeSize(variableType);
            const size_t variableSize = getSizeInBytes(typeSize);
            if (mLimits.MaxVariableSizeInBytes && variableSize > mLimits.MaxVariableSizeInBytes)
            {
                error(asSymbol->getLine(),
                      "Size of declared variable exceeds implementation-defined limit",
                      asSymbol->getName());
                return false;
            }

            const bool isPrivate = variableType.getQualifier() == EvqTemporary ||
                                   variableType.getQualifier() == EvqGlobal ||
                                   variableType.getQualifier() == EvqConst;
            if (isPrivate)
            {
                if (mLimits.MaxPrivateVariableSizeInBytes &&
                    variableSize > mLimits.MaxPrivateVariableSizeInBytes)
                {
                    error(asSymbol->getLine(),
                          "Size of declared private variable exceeds implementation-defined limit",
                          asSymbol->getName());
                    return false;
                }
                mTotalPrivateVariablesSize += variableSize;
            }

            // The uniforms that CollectVariables will list. A declaration without a name is pruned
            // before that.
            if (variableType.getQualifier() == EvqUniform &&
                variableType.getInterfaceBlock() == nullptr &&
                variable.symbolType() != SymbolType::Empty)
            {
                mTotalUniformComponents += typeSize.packedComponents;
            }
        }

        return true;
    }

    // A parameter is a variable of its function. An |out| parameter is written member by member.
    void visitFunctionPrototype(TIntermFunctionPrototype *node) override
    {
        const TFunction *function = node->getFunction();
        for (size_t paramIndex = 0; paramIndex < function->getParamCount(); ++paramIndex)
        {
            const size_t paramSize =
                getSizeInBytes(getTypeSize(function->getParam(paramIndex)->getType()));
            if ((mLimits.MaxVariableSizeInBytes && paramSize > mLimits.MaxVariableSizeInBytes) ||
                (mLimits.MaxPrivateVariableSizeInBytes &&
                 paramSize > mLimits.MaxPrivateVariableSizeInBytes))
            {
                error(node->getLine(),
                      "Size of function parameter exceeds implementation-defined limit",
                      function->name());
                return;
            }
        }
    }

    void validateTotalPrivateVariableSize()
    {
        if (mTotalPrivateVariablesSize > mLimits.MaxPrivateVariableSizeInBytes)
        {
            mDiagnostics->error(
                TSourceLoc{},
                "Total size of declared private variables exceeds implementation-defined limit",
                "");
        }
    }

    // CheckVariablesInPackingLimits lists each element of each uniform before it packs them. Every
    // component has a place of its own there, so more components than places never fit.
    void validateTotalUniformComponents()
    {
        constexpr uint64_t kComponentsPerVector = 4;
        if (mMaxUniformVectors != 0 &&
            ValueOrMax(mTotalUniformComponents) > kComponentsPerVector * mMaxUniformVectors)
        {
            mDiagnostics->globalError("too many uniforms");
        }
    }

  private:
    static size_t ValueOrMax(const CheckedSize &size)
    {
        return size.ValueOrDefault(std::numeric_limits<size_t>::max());
    }

    static size_t getSizeInBytes(const TypeSize &size)
    {
        return ValueOrMax(size.components * BlockLayoutEncoder::kBytesPerComponent);
    }

    static CheckedSize Align(CheckedSize size, size_t alignment)
    {
        size += alignment - 1;
        size /= alignment;
        size *= alignment;
        return size;
    }

    void error(TSourceLoc loc, const char *reason, const ImmutableString &token)
    {
        mDiagnostics->error(loc, reason, token.data());
    }

    // Looks at the type only, not at each element of an array: the time does not depend on the
    // sizes of the arrays.
    TypeSize getTypeSize(const TType &type)
    {
        constexpr size_t kRegister = BlockLayoutEncoder::kComponentsPerRegister;

        TypeSize size;
        if (type.getStruct() != nullptr)
        {
            size = getSizeOfFields(type.getStruct());
        }
        else if (type.getInterfaceBlock() != nullptr)
        {
            size = getSizeOfFields(type.getInterfaceBlock());
        }
        else
        {
            const GLenum glType   = GLVariableType(type);
            size.packedComponents = static_cast<size_t>(GetTypePackingRows(glType)) *
                                    static_cast<size_t>(GetTypePackingComponentsPerRow(glType));
            if (gl::IsOpaqueType(glType))
            {
                // Takes no space in a block.
            }
            else if (gl::IsMatrixType(glType))
            {
                // Since the size limit's arbitrary, it doesn't matter
                // whether the row-major layout is correctly determined.
                size.components =
                    static_cast<size_t>(gl::MatrixRegisterCount(glType, false)) * kRegister;
                size.alignment = kRegister;
            }
            else
            {
                const size_t count = static_cast<size_t>(gl::VariableComponentCount(glType));
                size.components    = type.isArray() ? kRegister : count;
                size.alignment     = type.isArray() ? kRegister : ComponentAlignment(count);
            }
        }

        for (unsigned int arraySize : type.getArraySizes())
        {
            size.components *= arraySize;
            size.packedComponents *= arraySize;
        }
        return size;
    }

    TypeSize getSizeOfFields(const TFieldListCollection *collection)
    {
        const auto known = mSizesOfFields.find(collection);
        if (known != mSizesOfFields.end())
        {
            return known->second;
        }

        TypeSize size;
        size.alignment = BlockLayoutEncoder::kComponentsPerRegister;
        for (const TField *field : collection->fields())
        {
            const TypeSize fieldSize = getTypeSize(*field->type());
            size.components          = Align(size.components, fieldSize.alignment);
            size.components += fieldSize.components;
            size.packedComponents += fieldSize.packedComponents;
        }
        size.components = Align(size.components, size.alignment);

        mSizesOfFields.emplace(collection, size);
        return size;
    }

    const ShBuiltInResources &mLimits;
    TDiagnostics *mDiagnostics;
    // 0 if the packing rules are not enforced.
    const unsigned int mMaxUniformVectors;

    std::unordered_map<const TFieldListCollection *, TypeSize> mSizesOfFields;
    size_t mTotalPrivateVariablesSize;
    CheckedSize mTotalUniformComponents = 0;
};

}  // namespace

bool ValidateTypeSizeLimitations(const ShBuiltInResources &limits,
                                 TIntermNode *root,
                                 TSymbolTable *symbolTable,
                                 TDiagnostics *diagnostics,
                                 unsigned int maxUniformVectors)
{
    ValidateTypeSizeLimitationsTraverser validate(limits, symbolTable, diagnostics,
                                                  maxUniformVectors);
    root->traverse(&validate);
    validate.validateTotalPrivateVariableSize();
    validate.validateTotalUniformComponents();
    return diagnostics->numErrors() == 0;
}

}  // namespace sh
