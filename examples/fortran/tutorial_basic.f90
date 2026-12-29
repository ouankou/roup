! Parses an OpenACC directive, and one with an error.
program tutorial_basic
    use, intrinsic :: iso_c_binding
    use roup_capi
    implicit none

    call parse(c_char_"!$acc parallel async(queue) private(values)", 2_c_size_t)
    call parse(c_char_"!$acc parallel async(", -1_c_size_t)

contains

    ! A directive with an error has -1 clauses.
    subroutine parse(source, expected)
        character(len=*, kind=c_char), intent(in) :: source
        integer(c_size_t), intent(in) :: expected
        type(c_ptr) :: address
        type(RoupParseResult), pointer :: result
        type(RoupDirective), pointer :: directive
        integer(c_size_t) :: clauses

        address = roup_parse_openacc(source, len(source, kind=c_size_t), &
            ROUP_HOST_STANDARD_FORTRAN2023, ROUP_SOURCE_FORM_FORTRAN_FREE, c_null_ptr)
        call c_f_pointer(address, result)
        clauses = -1
        if (c_associated(result%openacc)) then
            call c_f_pointer(result%openacc, directive)
            clauses = directive%clauses%count
        end if
        print "(a, i0)", source // ": ", clauses
        if (clauses /= expected) error stop "unexpected number of clauses"
        call roup_free(address)
    end subroutine
end program
