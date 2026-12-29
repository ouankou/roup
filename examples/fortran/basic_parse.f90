! Parses an OpenMP directive and counts its clauses.
program basic_parse
    use, intrinsic :: iso_c_binding
    use roup_capi
    implicit none

    character(len=*, kind=c_char), parameter :: source = &
        c_char_"!$omp parallel private(value)"
    type(c_ptr) :: address
    type(RoupParseResult), pointer :: result
    type(RoupDirective), pointer :: directive

    address = roup_parse_openmp(source, len(source, kind=c_size_t), &
        ROUP_HOST_STANDARD_FORTRAN2023, ROUP_SOURCE_FORM_FORTRAN_FREE, c_null_ptr)
    call c_f_pointer(address, result)
    if (.not. c_associated(result%openmp)) error stop "the directive is refused"

    call c_f_pointer(result%openmp, directive)
    print "(a, i0, a)", "a directive with ", directive%clauses%count, " clause"
    if (directive%clauses%count /= 1) error stop "unexpected number of clauses"
    call roup_free(address)
end program
