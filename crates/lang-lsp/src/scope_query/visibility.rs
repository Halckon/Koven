//! 编辑候选缺少已解析引用时，复用前端的项目可见性与现有词法门禁。
use lang_frontend::name_resolution::{
    CompilationUnitNames, DeclarationVisibility, SourceUnitId, UnitDeclaration,
};

pub(crate) fn declaration_accessible(
    names: &CompilationUnitNames,
    caller: SourceUnitId,
    decl: &UnitDeclaration,
) -> bool {
    let units = names.index().source_units();
    let owner = decl.source_unit();
    units[caller.index()].can_access(
        &units[owner.index()],
        decl.visibility(),
        crate::completion_kernel::top_level_accessible(caller == owner, decl.visibility()),
    )
}

pub(crate) fn member_accessible(
    names: &CompilationUnitNames,
    caller: SourceUnitId,
    owner: &UnitDeclaration,
    visibility: DeclarationVisibility,
    inside: bool,
) -> bool {
    let units = names.index().source_units();
    units[caller.index()].can_access(
        &units[owner.source_unit().index()],
        visibility,
        crate::completion_kernel::member_accessible(inside, visibility),
    )
}
