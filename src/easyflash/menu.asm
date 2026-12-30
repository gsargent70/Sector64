; The start menu of the EasyFlash cartridges Sector64 makes (FMT-30).
; Written for Sector64; no EasyFlash, EasyAPI or EasyProg code is used.
;
;   64tass -b -o menu.bin menu.asm
;
; tests/easyflash_menu.rs assembles this again and compares it with menu.bin,
; which src/easyflash.rs puts in the cartridge:
;
;   menu.bin 0000-07FF   bank 0, ROML: this code at $8000
;            0800-0BFF   bank 0, ROMH, last 1K: the reset code at $FC00
;
; easyflash.rs fills in `count`, `title`, `footer` and the directory, which
; follows this code from $8800: 32 bytes for each program:
;
;    0  name, 16 screen codes          22  how it starts: 0 RUN, 1 call
;   16  load address                   23  the address to call
;   18  whole pages, then bytes over   25  the address after its last byte
;   20  first bank, then the high      27  its blocks, 5 screen codes
;       byte of where it is in it
;
; The programs are in banks 1 to 63, each bank 16K from $8000, each program
; at the start of a page.

        .cpu "6502"

dir     = $8800
rows    = 20            ; programs on the screen at once
width   = 28            ; of a line in the list
screen  = $0400
names   = screen+2*40+6 ; the list's top left corner
colours = $D800-screen

bank_reg = $DE00
mode_reg = $DE02
sixteen = $87           ; ROML at $8000, ROMH at $A000, the LED on
away    = $04           ; no cartridge

; Zero page BASIC would use; it isn't running.
top     = $02           ; the first program shown
cur     = $03           ; the one picked
row     = $04
index   = $05
mask    = $06           ; $80 on the picked line
ink     = $07
joy     = $08           ; the joystick as last seen
again   = $09           ; when to take a held joystick as another push
want    = $0A
ptr     = $FB
scr     = $FD
col     = $0B
line    = $0200         ; a line being made
ram     = $0334         ; the loader runs here, in the tape buffer

        * = $8000

main    jsr $FF84       ; the chips
        jsr $FF87       ; memory: it stops at the cartridge,
        jsr $FF8A       ; vectors
        jsr $FF81       ; and the screen
        lda #0          ; but a program gets all of BASIC's memory
        sta $0283
        lda #$A0
        sta $0284
        lda #<nmi       ; RESTORE does nothing here
        sta $0318
        lda #>nmi
        sta $0319
        cli
        ldx #39
-       lda title,x
        ora #$80
        sta screen,x
        lda help,x
        sta screen+23*40,x
        lda footer,x
        sta screen+24*40,x
        dex
        bpl -
        lda #0
        sta top
        sta cur
        sta joy

; The list, from `top`.
draw    lda #<names
        sta scr
        sta col
        lda #>names
        sta scr+1
        clc
        adc #>colours
        sta col+1
        lda top
        sta index
        lda #rows
        sta row
nextrow ldy #width-1
        lda #$20
-       sta line,y
        dey
        bpl -
        iny             ; 0
        sty mask
        lda #14
        sta ink
        lda index
        cmp top         ; past 255 it comes round to less than the first
        bcc show
        cmp count
        bcs show
        jsr entry
        ldy #15
-       lda (ptr),y
        sta line+1,y
        dey
        bpl -
        ldy #27
-       lda (ptr),y
        sta line-27+22,y
        iny
        cpy #32
        bne -
        lda index
        cmp cur
        bne show
        lda #$80
        sta mask
        lda #1
        sta ink
show    ldy #width-1
-       lda line,y
        ora mask
        sta (scr),y
        lda ink
        sta (col),y
        dey
        bpl -
        clc
        lda scr
        adc #40
        sta scr
        sta col
        lda scr+1
        adc #0
        sta scr+1
        clc
        adc #>colours
        sta col+1
        inc index
        dec row
        bne nextrow

        ; "MORE" above and below, when there is.
        ldy #$20
        lda top
        beq +
        ldy #$80
+       ldx #0
        jsr more
        ldy #$20
        lda count
        sec
        sbc top
        cmp #rows+1
        bcc +
        ldy #$80
+       ldx #21*40/4    ; four times, so it fits a byte
        jsr more

; Wait for a key or the joystick in port 2.
wait    jsr $FFE4
        beq stick
        cmp #$11
        bne +
        jmp down
+       cmp #$91
        bne +
        jmp up
+       cmp #$1D
        bne +
        jmp right
+       cmp #$9D
        bne +
        jmp left
+       cmp #$13
        bne +
        jmp home
+       cmp #$0D
        bne +
        jmp launch
+       cmp #$03
        bne +
        jmp leave
+       cmp #$20
        bcc wait
        cmp #$60
        bcs wait
        cmp #$40        ; a letter's or number's screen code
        bcc +
        sbc #$40
+       sta want
        jmp find

stick   lda $DC00
        eor #$FF
        and #$1F
        cmp joy
        beq held
        sta joy
        tax
        beq wait
        lda $A2         ; a held stick waits a third of a second,
        clc
        adc #20
        sta again
        bne act
        beq act
held    tax
        beq wait
        cmp #$10        ; (the button doesn't repeat)
        bcs wait
        lda $A2
        sec
        sbc again
        bmi wait
        lda $A2         ; then moves every fifteenth
        clc
        adc #4
        sta again
act     txa
        lsr a
        bcs up
        lsr a
        bcs down
        lsr a
        bcs left
        lsr a
        bcs right
        jmp launch

down    ldx cur
        inx
        cpx count
        bcs tostay
        stx cur
        jmp fit
up      ldx cur
        beq tostay
        dec cur
        jmp fit
home    lda #0
        beq setcur
left    lda cur
        sec
        sbc #rows
        bcs setcur
        lda #0
        beq setcur
right   lda cur
        clc
        adc #rows
        bcs last
        cmp count
        bcc setcur
last    ldx count
        dex
        txa
setcur  sta cur
fit     lda cur         ; keep the picked one in view
        cmp top
        bcs +
        sta top
+       sec
        sbc top
        cmp #rows
        bcc +
        lda cur
        sbc #rows-1
        sta top
+       jmp draw
tostay  jmp wait

; The next program whose name begins with `want`.
find    lda cur
        sta index
-       inc index
        lda index
        cmp count
        bcc +
        lda #0
        sta index
+       jsr entry
        ldy #0
        lda (ptr),y
        cmp want
        beq +
        lda index
        cmp cur
        bne -
        jmp wait
+       lda index
        jmp setcur

; "MORE", or blanks, on the line above or below the list: Y is $20 for
; blanks, X the line's place over 4.
more    sty want
        txa
        ldx #0
        stx scr+1
        asl a
        rol scr+1
        asl a
        rol scr+1
        clc
        adc #<(names-40+12)
        sta scr
        lda scr+1
        adc #>(names-40+12)
        sta scr+1
        ldy #3
-       lda #$20
        bit want
        bpl +
        lda moretxt,y
+       sta (scr),y
        dey
        bpl -
        rts

; Point `ptr` at entry A.
entry   sta ptr
        lda #0
        sta ptr+1
        ldx #5
-       asl ptr
        rol ptr+1
        dex
        bne -
        clc
        lda ptr+1
        adc #>dir
        sta ptr+1
nothing rts

nmi     rti

; Off to BASIC, the cartridge gone.
leave   sei
        ldx #offend-off
-       lda off-1,x
        sta ram-1,x
        dex
        bne -
        jmp ram
off     lda #away
        sta mode_reg
        jmp ($FFFC)
offend

; Start the picked program. A cartridge can't switch itself while its own
; code runs, so the rest is copied to RAM first.
launch  sei
        jsr $FF8A       ; RESTORE as usual again
        jsr $FF81       ; a clean screen
        ldx #loadend-loader
-       lda loader-1,x
        sta ram-1,x
        dex
        bne -
        lda cur
        jsr entry
        ldy #16
-       lda (ptr),y
        sta pload-16,y
        iny
        cpy #27
        bne -
        jmp go

loader  .logical ram
pload   .word 0         ; the entry, from its load address on
ppages  .byte 0
pover   .byte 0
pbank   .byte 0
ppage   .byte 0
pstart  .byte 0
pcall   .word 0
pend    .word 0

go      ldx #$FB
        txs
        lda #away
        sta mode_reg
        jsr $E453       ; BASIC's vectors,
        jsr $E3BF       ; its memory,
        jsr $A644       ; and NEW, before the program goes in
        lda #8          ; a program that loads more looks on drive 8
        sta $BA
        lda pbank
        sta bank_reg
        lda #sixteen
        sta mode_reg
        ldy #0
        sty ptr
        lda ppage
        sta ptr+1
        lda pload
        sta scr
        lda pload+1
        sta scr+1
nextpg  lda ppages
        bne whole
        lda pover       ; the last, part page
        beq loaded
        sta upto+1
whole   lda (ptr),y     ; from the cartridge
        ldx #$34
        stx $01
        sta (scr),y     ; to RAM, whatever else is there
        ldx #$37
        stx $01
        iny
upto    cpy #0
        bne whole
        lda ppages
        beq loaded
        dec ppages
        inc scr+1
        inc ptr+1
        lda ptr+1
        cmp #$C0
        bne nextpg
        lda #$80
        sta ptr+1
        inc pbank
        lda pbank
        sta bank_reg
        bne nextpg      ; always
loaded  lda #away
        sta mode_reg
        lda pend        ; where it ends, as LOAD leaves it
        sta $2D
        sta $AE
        lda pend+1
        sta $2E
        sta $AF
        cli
        lda pstart
        bne call
        jsr $A659       ; CLR,
        jsr $A533       ; its line links,
        jmp $A7AE       ; and run it
call    jsr +
        jmp ($A002)     ; when it returns: READY.
+       jmp (pcall)
        .here
loadend
        .cerror loadend-loader > $CC, "the loader is too long for the tape buffer"

        .enc "screen"
moretxt .text "MORE"
help    .text "  CRSR OR JOYSTICK 2, RETURN OR FIRE    "
        .cerror * > $8700, "the menu is too long"

        .fill $8700-*, $FF
count   .byte 0
title   .fill 40, $20
footer  .fill 40, $20
        .fill $8800-*, $FF

; The reset code. An EasyFlash starts with bank 0's ROMH at $E000 and only
; the first 4K of RAM there.
        .logical $FC00
reset   sei
        cld
        ldx #$FF
        txs
        lda #$37        ; $01 before $00
        sta $01
        lda #$2F
        sta $00
        lda #$08
        sta $D016
        ldx #0          ; until the RAM holds it
-       lda hop,x
        sta $0100,x
        cmp $0100,x
        bne -
        inx
        cpx #hopend-hop
        bne -
        lda #$FF        ; RUN/STOP or C= held: no cartridge, please
        sta $DC02
        ldx #0
        stx $DC03
        lda #$7F
        sta $DC00
        nop
        nop
        nop
        ldy #sixteen
        lda $DC01
        and #$A0
        cmp #$A0
        beq +
        ldy #away
+       jmp $0100
hop     sty mode_reg
        cpy #away
        beq +
        jmp main
+       jmp ($FFFC)
hopend
ignore  rti
        .fill $FFFA-*, $FF
        .word ignore, reset, ignore
        .here
