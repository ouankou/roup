//! The versions and host languages that have a directive.
//!
//! The tables are matches over the kinds of directives, so that the compiler
//! refuses a kind without a version.

use crate::ast::{AccDirectiveKind, OmpDirectiveKind};
use crate::version::{DirectiveVersion, HostLanguage, OpenAccVersion, OpenMpVersion, VersionSet};

/// The host languages that have a directive
#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub enum LanguageAvailability {
    All,
    CAndCpp,
    Fortran,
}

impl LanguageAvailability {
    #[must_use]
    pub const fn supports(self, language: HostLanguage) -> bool {
        match self {
            Self::All => true,
            Self::CAndCpp => matches!(language, HostLanguage::C | HostLanguage::Cpp),
            Self::Fortran => matches!(language, HostLanguage::Fortran),
        }
    }
}

/// The versions and host languages that have a directive
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DirectiveAvailability<V: DirectiveVersion> {
    introduced: V,
    removed: Option<V>,
    languages: LanguageAvailability,
}

impl<V: DirectiveVersion> DirectiveAvailability<V> {
    const fn since(introduced: V, languages: LanguageAvailability) -> Self {
        Self {
            introduced,
            removed: None,
            languages,
        }
    }

    const fn until(self, removed: V) -> Self {
        Self {
            removed: Some(removed),
            ..self
        }
    }

    #[must_use]
    pub const fn introduced(self) -> V {
        self.introduced
    }

    /// The first version that does not have the directive any more
    #[must_use]
    pub const fn removed(self) -> Option<V> {
        self.removed
    }

    #[must_use]
    pub const fn languages(self) -> LanguageAvailability {
        self.languages
    }

    /// The versions whose parsers accept the directive.
    ///
    /// These are all versions since it was introduced: programs may use a
    /// directive that a later version deprecates or removes.
    #[must_use]
    pub fn version_interval(self) -> VersionSet<V> {
        VersionSet::since(self.introduced)
    }
}

#[must_use]
pub const fn openmp_directive_availability(
    kind: OmpDirectiveKind,
) -> DirectiveAvailability<OpenMpVersion> {
    use DirectiveAvailability as Availability;
    use LanguageAvailability::{All, CAndCpp, Fortran};
    use OmpDirectiveKind as D;
    use OpenMpVersion as V;

    match kind {
        D::Atomic
        | D::Barrier
        | D::Critical
        | D::Flush
        | D::Ordered
        | D::Parallel
        | D::ParallelSections
        | D::Section
        | D::Sections
        | D::Single
        | D::Threadprivate => Availability::since(V::V1_0, All),
        D::Master => Availability::since(V::V1_0, All).until(V::V6_0),
        D::For | D::ParallelFor => Availability::since(V::V1_0, CAndCpp),
        D::Do
        | D::EndAtomic
        | D::EndCritical
        | D::EndDo
        | D::EndOrdered
        | D::EndParallel
        | D::EndParallelDo
        | D::EndParallelSections
        | D::EndSections
        | D::EndSingle
        | D::ParallelDo => Availability::since(V::V1_0, Fortran),
        D::EndMaster => Availability::since(V::V1_0, Fortran).until(V::V6_0),
        D::ParallelWorkshare | D::Workshare => Availability::since(V::V2_0, Fortran),
        D::EndParallelWorkshare | D::EndWorkshare => Availability::since(V::V2_0, Fortran),
        D::Task | D::Taskwait | D::Taskyield => Availability::since(V::V3_0, All),
        D::EndTask => Availability::since(V::V3_0, Fortran),
        D::Cancel
        | D::CancellationPoint
        | D::DeclareReduction
        | D::DeclareSimd
        | D::DeclareTarget
        | D::Distribute
        | D::DistributeSimd
        | D::Simd
        | D::Target
        | D::TargetData
        | D::TargetUpdate
        | D::Taskgroup
        | D::Teams => Availability::since(V::V4_0, All),
        D::DistributeParallelFor
        | D::DistributeParallelForSimd
        | D::EndDeclareTarget
        | D::ForSimd
        | D::ParallelForSimd => Availability::since(V::V4_0, CAndCpp),
        D::DistributeParallelDo
        | D::DistributeParallelDoSimd
        | D::DoSimd
        | D::EndDistribute
        | D::EndDistributeParallelDo
        | D::EndDistributeParallelDoSimd
        | D::EndDistributeSimd
        | D::EndDoSimd
        | D::EndParallelDoSimd
        | D::EndSimd
        | D::EndTaskgroup
        | D::EndTeams
        | D::ParallelDoSimd => Availability::since(V::V4_0, Fortran),
        D::TargetEnterData
        | D::TargetExitData
        | D::TargetParallel
        | D::TargetSimd
        | D::TargetTeams
        | D::TargetTeamsDistribute
        | D::TargetTeamsDistributeSimd
        | D::Taskloop
        | D::TaskloopSimd
        | D::TeamsDistribute
        | D::TeamsDistributeSimd => Availability::since(V::V4_5, All),
        D::TargetParallelFor
        | D::TargetParallelForSimd
        | D::TargetTeamsDistributeParallelFor
        | D::TargetTeamsDistributeParallelForSimd
        | D::TeamsDistributeParallelFor
        | D::TeamsDistributeParallelForSimd => Availability::since(V::V4_5, CAndCpp),
        D::EndTarget
        | D::EndTargetData
        | D::EndTargetParallel
        | D::EndTargetParallelDo
        | D::EndTargetParallelDoSimd
        | D::EndTargetSimd
        | D::EndTargetTeams
        | D::EndTargetTeamsDistribute
        | D::EndTargetTeamsDistributeParallelDo
        | D::EndTargetTeamsDistributeParallelDoSimd
        | D::EndTargetTeamsDistributeSimd
        | D::EndTaskloop
        | D::EndTaskloopSimd
        | D::EndTeamsDistribute
        | D::EndTeamsDistributeParallelDo
        | D::EndTeamsDistributeParallelDoSimd
        | D::EndTeamsDistributeSimd
        | D::TargetParallelDo
        | D::TargetParallelDoSimd
        | D::TargetTeamsDistributeParallelDo
        | D::TargetTeamsDistributeParallelDoSimd
        | D::TeamsDistributeParallelDo
        | D::TeamsDistributeParallelDoSimd => Availability::since(V::V4_5, Fortran),
        D::Allocate
        | D::BeginMetadirective
        | D::DeclareMapper
        | D::DeclareVariant
        | D::Depobj
        | D::EndMetadirective
        | D::Loop
        | D::Metadirective
        | D::Requires
        | D::Scan
        | D::ParallelLoop
        | D::TargetParallelLoop
        | D::TargetTeamsLoop
        | D::TeamsLoop => Availability::since(V::V5_0, All),
        D::EndLoop
        | D::EndParallelLoop
        | D::EndTargetParallelLoop
        | D::EndTargetTeamsLoop
        | D::EndTeamsLoop => Availability::since(V::V5_0, Fortran),
        D::MasterTaskloop
        | D::MasterTaskloopSimd
        | D::ParallelMaster
        | D::ParallelMasterTaskloop
        | D::ParallelMasterTaskloopSimd => Availability::since(V::V5_0, All).until(V::V6_0),
        D::EndMasterTaskloop
        | D::EndMasterTaskloopSimd
        | D::EndParallelMaster
        | D::EndParallelMasterTaskloop
        | D::EndParallelMasterTaskloopSimd => Availability::since(V::V5_0, Fortran).until(V::V6_0),
        D::Assume
        | D::Assumes
        | D::Dispatch
        | D::Error
        | D::Interop
        | D::Masked
        | D::MaskedTaskloop
        | D::MaskedTaskloopSimd
        | D::Nothing
        | D::ParallelMasked
        | D::ParallelMaskedTaskloop
        | D::ParallelMaskedTaskloopSimd
        | D::Scope
        | D::Tile
        | D::Unroll => Availability::since(V::V5_1, All),
        D::BeginAssumes
        | D::BeginDeclareTarget
        | D::BeginDeclareVariant
        | D::EndAssumes
        | D::EndDeclareVariant => Availability::since(V::V5_1, CAndCpp),
        D::EndAssume
        | D::EndMasked
        | D::EndMaskedTaskloop
        | D::EndMaskedTaskloopSimd
        | D::EndParallelMasked
        | D::EndParallelMaskedTaskloop
        | D::EndParallelMaskedTaskloopSimd
        | D::EndScope
        | D::EndTile
        | D::EndUnroll => Availability::since(V::V5_1, Fortran),
        D::Allocators | D::EndAllocators | D::EndDispatch => Availability::since(V::V5_2, Fortran),
        D::DeclareInduction
        | D::Fuse
        | D::Groupprivate
        | D::Interchange
        | D::ParallelSingle
        | D::Reverse
        | D::Split
        | D::Stripe
        | D::TargetLoop
        | D::TaskIteration
        | D::Taskgraph => Availability::since(V::V6_0, All),
        D::EndFuse
        | D::EndInterchange
        | D::EndParallelSingle
        | D::EndReverse
        | D::EndSplit
        | D::EndStripe
        | D::EndTargetLoop
        | D::EndTargetTeamsWorkdistribute
        | D::EndTaskgraph
        | D::EndTeamsWorkdistribute
        | D::EndWorkdistribute
        | D::TargetTeamsWorkdistribute
        | D::TeamsWorkdistribute
        | D::Workdistribute => Availability::since(V::V6_0, Fortran),
    }
}

#[must_use]
pub const fn openacc_directive_availability(
    kind: AccDirectiveKind,
) -> DirectiveAvailability<OpenAccVersion> {
    use AccDirectiveKind as D;
    use DirectiveAvailability as Availability;
    use LanguageAvailability::{All, Fortran};
    use OpenAccVersion as V;

    match kind {
        D::Cache
        | D::Data
        | D::Declare
        | D::HostData
        | D::Kernels
        | D::KernelsLoop
        | D::Loop
        | D::Parallel
        | D::ParallelLoop
        | D::Update
        | D::Wait => Availability::since(V::V1_0, All),
        D::End => Availability::since(V::V1_0, Fortran),
        D::Atomic | D::EnterData | D::ExitData | D::Routine => Availability::since(V::V2_0, All),
        D::Init | D::Set | D::Shutdown => Availability::since(V::V2_5, All),
        D::Serial | D::SerialLoop => Availability::since(V::V2_6, All),
    }
}

/// The OpenMP versions that have a directive in a host language.
///
/// OpenMP 1.1 was a Fortran-only release, so it is removed from C and C++
/// result sets even for directives otherwise available since 1.0.
#[must_use]
pub fn openmp_compatible_versions(
    availability: DirectiveAvailability<OpenMpVersion>,
    language: HostLanguage,
) -> VersionSet<OpenMpVersion> {
    if !availability.languages().supports(language) {
        return VersionSet::empty();
    }

    let mut versions = availability.version_interval();
    if !matches!(language, HostLanguage::Fortran) {
        versions.remove(OpenMpVersion::V1_1);
    }
    versions
}

#[must_use]
pub fn openacc_compatible_versions(
    availability: DirectiveAvailability<OpenAccVersion>,
    language: HostLanguage,
) -> VersionSet<OpenAccVersion> {
    if availability.languages().supports(language) {
        availability.version_interval()
    } else {
        VersionSet::empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn historical_master_remains_accepted_in_openmp_six() {
        for (kind, introduced) in [
            (OmpDirectiveKind::Master, OpenMpVersion::V1_0),
            (OmpDirectiveKind::ParallelMaster, OpenMpVersion::V5_0),
        ] {
            let availability = openmp_directive_availability(kind);
            let versions = openmp_compatible_versions(availability, HostLanguage::C);

            assert!(versions.contains(introduced));
            assert!(versions.contains(OpenMpVersion::V5_2));
            assert!(versions.contains(OpenMpVersion::V6_0));
        }
    }

    #[test]
    fn combined_loop_directives_came_in_two_versions() {
        use OmpDirectiveKind as D;
        for (kind, version) in [
            (D::ParallelLoop, OpenMpVersion::V5_0),
            (D::EndParallelLoop, OpenMpVersion::V5_0),
            (D::TargetParallelLoop, OpenMpVersion::V5_0),
            (D::EndTargetParallelLoop, OpenMpVersion::V5_0),
            // Only the grammar of OpenMP 6.0 has it.
            (D::TargetLoop, OpenMpVersion::V6_0),
            (D::EndTargetLoop, OpenMpVersion::V6_0),
        ] {
            assert_eq!(openmp_directive_availability(kind).introduced(), version);
        }
    }

    #[test]
    fn openmp_one_point_one_is_fortran_only() {
        let availability = openmp_directive_availability(OmpDirectiveKind::Parallel);
        let c_versions = openmp_compatible_versions(availability, HostLanguage::C);
        let fortran_versions = openmp_compatible_versions(availability, HostLanguage::Fortran);

        assert!(!c_versions.contains(OpenMpVersion::V1_1));
        assert!(fortran_versions.contains(OpenMpVersion::V1_1));
    }

    #[test]
    fn directives_of_one_language_have_no_versions_in_others() {
        let omp_do = openmp_directive_availability(OmpDirectiveKind::Do);
        assert!(openmp_compatible_versions(omp_do, HostLanguage::C).is_empty());
        assert!(
            openmp_compatible_versions(omp_do, HostLanguage::Fortran).contains(OpenMpVersion::V1_0)
        );

        let acc_end = openacc_directive_availability(AccDirectiveKind::End);
        assert!(openacc_compatible_versions(acc_end, HostLanguage::Cpp).is_empty());
        assert!(
            openacc_compatible_versions(acc_end, HostLanguage::Fortran)
                .contains(OpenAccVersion::V1_0)
        );
    }

    #[test]
    fn openacc_serial_was_introduced_in_two_point_six() {
        let availability = openacc_directive_availability(AccDirectiveKind::Serial);

        assert_eq!(availability.introduced(), OpenAccVersion::V2_6);
        assert!(
            !availability
                .version_interval()
                .contains(OpenAccVersion::V2_5)
        );
        assert!(
            availability
                .version_interval()
                .contains(OpenAccVersion::V2_6)
        );
    }
}
