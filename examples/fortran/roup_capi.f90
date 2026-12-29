! The part of roup.h that the examples use. A structure has to list all members
! in front of those that a program reads.
module roup_capi
    use, intrinsic :: iso_c_binding
    implicit none
    private

    ! The values of enums count from 0 in the order of roup.h.
    integer(c_int), parameter, public :: ROUP_HOST_STANDARD_FORTRAN2023 = 17
    integer(c_int), parameter, public :: ROUP_SOURCE_FORM_FORTRAN_FREE = 1

    type, bind(C), public :: RoupParseResult
        type(c_ptr) :: openmp
        type(c_ptr) :: openacc
        type(c_ptr) :: error
    end type

    type, bind(C), public :: RoupList
        type(c_ptr) :: items
        integer(c_size_t) :: count
    end type

    ! The first members of a directive. Both dialects have the same.
    type, bind(C), public :: RoupDirective
        integer(c_int) :: kind
        type(c_ptr) :: parameter
        type(RoupList) :: clauses
    end type

    public :: roup_parse_openmp, roup_parse_openacc, roup_free

    interface
        function roup_parse_openmp(source, length, host, source_form, version) &
                bind(C) result(output)
            import :: c_char, c_int, c_ptr, c_size_t
            character(kind=c_char), intent(in) :: source(*)
            integer(c_size_t), value :: length
            integer(c_int), value :: host
            integer(c_int), value :: source_form
            type(c_ptr), value :: version
            type(c_ptr) :: output
        end function

        function roup_parse_openacc(source, length, host, source_form, version) &
                bind(C) result(output)
            import :: c_char, c_int, c_ptr, c_size_t
            character(kind=c_char), intent(in) :: source(*)
            integer(c_size_t), value :: length
            integer(c_int), value :: host
            integer(c_int), value :: source_form
            type(c_ptr), value :: version
            type(c_ptr) :: output
        end function

        subroutine roup_free(result) bind(C)
            import :: c_ptr
            type(c_ptr), value :: result
        end subroutine
    end interface
end module
