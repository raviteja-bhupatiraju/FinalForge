open Parallel.Mapreduce

let () =
  let domains = default_domains () in
  Printf.printf "Using %d domain(s) (this machine recommends %d)\n\n" domains
    (Domain.recommended_domain_count ());

  print_endline "== Primes below 3,000,000 ==";
  let s, ts = time (fun () -> count_primes_seq 3_000_000) in
  let p, tp =
    with_pool ~domains (fun pool ->
        time (fun () -> count_primes_par pool 3_000_000))
  in
  Printf.printf
    "  sequential: %d primes in %.2fs\n\
    \  parallel:   %d primes in %.2fs (%.1fx)\n"
    s ts p tp (ts /. tp);

  print_endline "\n== Word counts in 200,000 reviews ==";
  let corpus = make_corpus ~seed:7 200_000 in
  let s, ts = time (fun () -> word_count_seq corpus) in
  let p, tp =
    with_pool ~domains (fun pool -> time (fun () -> word_count_par pool corpus))
  in
  Printf.printf "  sequential %.2fs, parallel %.2fs, same answer: %b\n" ts tp
    (SMap.equal ( = ) s p);
  List.iter (fun (w, n) -> Printf.printf "  %-10s %d\n" w n) (top 5 p);

  print_endline "\n== Monte Carlo pi, 20 million darts ==";
  let one = with_pool ~domains:1 (fun pool -> estimate_pi pool 20_000_000) in
  let many = with_pool ~domains (fun pool -> estimate_pi pool 20_000_000) in
  Printf.printf "  1 domain:  %.6f\n  %d domains: %.6f   (identical: %b)\n" one
    domains many (one = many);

  print_endline "\n== Counting from many domains ==";
  Printf.printf "  Atomic: %d (expected %d)\n"
    (count_with_atomic ~domains:4 ~per_domain:250_000)
    1_000_000;
  Printf.printf "  Mutex:  %d (expected %d)\n"
    (count_with_mutex ~domains:4 ~per_domain:250_000)
    1_000_000
