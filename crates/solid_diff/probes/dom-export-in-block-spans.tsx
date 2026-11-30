// solid-fuzz finding (seed 0xc011ec7, #4569, #28419, #53305, #96147; shrunk): an `export` of a
// declaration in a block. Its fix (drop `export`) read the source between the statement's start
// and its declaration's, and panicked on a tree whose spans are not the source's (the span
// property deals them out in reverse). Such a tree now gets the error without the fix.
{export const o=1}
