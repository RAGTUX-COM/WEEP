# The HTML Standard's obsolete attributes

`obsolete-attributes.txt` lists the attributes the HTML Standard gives as obsolete on elements
that are still part of the language (its section "Non-conforming features",
<https://html.spec.whatwg.org/multipage/obsolete.html>), each with the elements it is obsolete
on, read by `tools/html/make_obsolete_attributes.py` on the date the file names. An entry the
standard gives with an exception is left out.

The standard is by WHATWG (Apple, Google, Mozilla, Microsoft) and is licensed under
[CC BY 4.0](https://creativecommons.org/licenses/by/4.0/); the list is taken from it, names
only. `crates/weep-syntax/src/obsolete.rs` reads it for the obsolete attribute inspection.
